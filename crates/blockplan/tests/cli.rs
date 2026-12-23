//! The command line: import, bound, solve, check, xlsx and wcnf on a made-up school, then
//! the exam timetable and exam room commands on its plan (with the workbook by exam room),
//! and whatif on a small school, with the exit codes CLI.md asks for.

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
    // 선택군 labels over the course names (학번 and 이름 merged down): the rows of the header,
    // each group, and who picked other than it says
    std::fs::write(
        p("선택군.csv"),
        "학번,이름,1군(택1),,,2군(택2),,\n,,물리학Ⅰ,화학Ⅰ,생명과학Ⅰ,한국지리,세계사,경제\n20101,김가람,O,,,O,O,\n20102,이나래,,O,O,O,,O\n",
    )
    .unwrap();
    let o = run(&["import", &p("선택군.csv"), "-o", &p("g.json")]);
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    for line in [
        "csv 형식, 과목마다 한 열, 고른 과목에 표시 (1~2번째 줄이 머리글)",
        "선택군 1군(택1): 물리학Ⅰ, 화학Ⅰ, 생명과학Ⅰ",
        "선택군 2군(택2): 한국지리, 세계사, 경제",
        "참고: 선택군 '1군(택1)'에서 1과목이 아닌 학생 1명: 20102(2과목)",
    ] {
        assert!(out(&o).lines().any(|l| l == line), "{line}\n{}", out(&o));
    }
    let o = run(&["import", &p("선택군.csv"), "--json"]);
    let j = line(&o);
    assert_eq!(j.get("findings").map(|f| json::to_string(f).matches("blockplan/import-note").count()), Some(1));
    // the blocks after them: each group's, and its courses only there
    let o = run(&["import", &p("선택군.csv"), "--by-groups", "--rooms", "4", "-o", &p("gb.json")]);
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    for line in [
        "선택군 1군(택1): 물리학Ⅰ, 화학Ⅰ, 생명과학Ⅰ (블록 1군)",
        "선택군 2군(택2): 한국지리, 세계사, 경제 (블록 2군-1, 2군-2)",
    ] {
        assert!(out(&o).lines().any(|l| l == line), "{line}\n{}", out(&o));
    }
    let gb = blockplan::project::parse(&std::fs::read_to_string(p("gb.json")).unwrap()).unwrap();
    let ids: Vec<(&str, Option<u32>)> = gb.model.blocks.iter().map(|b| (b.id.as_str(), b.rooms)).collect();
    assert_eq!(ids, [("1군", Some(4)), ("2군-1", Some(4)), ("2군-2", Some(4))]);
    for c in &gb.model.courses {
        let want: &[usize] =
            if ["물리학Ⅰ", "화학Ⅰ", "생명과학Ⅰ"].contains(&c.id.as_str()) { &[0] } else { &[1, 2] };
        assert_eq!(c.blocks, want, "{}", c.id);
    }
    let o = run(&["import", &p("선택군.csv"), "--by-groups", "--json"]);
    assert_eq!(line(&o).get("group_blocks").map(|g| json::to_string(g).matches("\"blocks\"").count()), Some(2));
    // a file without 선택군: said so; --by-groups gives the blocks, and is import's alone
    let o = run(&["import", &p("신청.csv"), "--by-groups"]);
    assert_eq!(o.status.code(), Some(1), "{}", out(&o));
    assert!(String::from_utf8_lossy(&o.stderr).contains("선택군이 없어요"), "{}", String::from_utf8_lossy(&o.stderr));
    for args in [&["import", "x.csv", "--by-groups", "--blocks", "5"][..], &["bound", "x.json", "--by-groups"]] {
        assert_eq!(run(args).status.code(), Some(2), "{args:?}");
    }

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

    // 수강 정정: 12 leave, 12 come. Solving again keeping that plan says what moved; check
    // --keep says the same of the plan, and the workbook has the sheet of the moved choices.
    let mut kids2: Vec<Kid> = kids[12..].to_vec();
    let mut more = common::kids(43, 12, 5);
    for (i, k) in more.iter_mut().enumerate() {
        k.class = 9;
        k.number = i as u32 + 1;
    }
    kids2.extend(more);
    std::fs::write(p("정정.csv"), cp949(&csv(&marks_rows(&kids2, "O")))).unwrap();
    let args = ["--blocks", "6", "--rooms", "10", "--max", "28", "--min", "5", "-o", &p("p2.json")];
    let o = run(&[&["import", &p("정정.csv")][..], &args].concat());
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let o = run(&["solve", &p("p2.json"), "--polls", "8000", "--keep", &p("plan.json"), "-o", &p("plan2.json")]);
    assert!(matches!(o.status.code(), Some(0 | 1)), "{}{}", out(&o), String::from_utf8_lossy(&o.stderr));
    let said = out(&o);
    let summary = said.lines().find(|l| l.starts_with("앞 편성의 선택 ")).unwrap_or_else(|| panic!("{said}"));
    let o = run(&["check", &p("p2.json"), &p("plan2.json"), "--keep", &p("plan.json")]);
    assert!(out(&o).lines().any(|l| l == summary), "{}", out(&o));
    let o = run(&["check", &p("p2.json"), &p("plan2.json"), "--keep", &p("plan.json"), "--json"]);
    let j = line(&o);
    let Some(Value::Arr(changes)) = j.get("keep").and_then(|k| k.get("changes")) else { panic!("{}", out(&o)) };
    let Some(Value::Arr(renamed)) = j.get("keep").and_then(|k| k.get("renamed")) else { panic!("{}", out(&o)) };
    let o = run(&["xlsx", &p("p2.json"), &p("plan2.json"), "--keep", &p("plan.json"), "-o", &p("정정.xlsx")]);
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    let sheets = blockplan::table::xlsx_sheets(&std::fs::read(p("정정.xlsx")).unwrap()).unwrap();
    assert_eq!(sheets.len(), 7);
    let (name, rows) = &sheets[6];
    assert_eq!((name.as_str(), rows[0][0].as_str()), ("바뀐 학생", summary));
    assert_eq!(rows[1][..4], ["학번", "이름", "과목", "바뀐 것"]);
    assert_eq!(rows.len(), 2 + changes.len() + renamed.len());
    // --keep goes with solve, check and xlsx, not with --start (usage, 2); a file without
    // sections is no earlier plan (input, 1)
    let keep = ["--keep", &p("plan.json")];
    assert_eq!(
        run(&[&["solve", &p("p2.json"), "--start", &p("plan.json")][..], &keep].concat()).status.code(),
        Some(2)
    );
    assert_eq!(run(&[&["bound", &p("p2.json")][..], &keep].concat()).status.code(), Some(2));
    let o = run(&["solve", &p("p2.json"), "--polls", "100", "--keep", &p("p.json")]);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("앞 편성 파일에 편성(sections)이 없어요"));

    // The exam week of that plan: drafted, solved, checked, written.
    let o = run(&["exam-draft", &p("p.json"), &p("plan.json"), "--days", "7", "--periods", "3", "-o", &p("exam.json")]);
    assert_eq!(o.status.code(), Some(0), "{}{}", out(&o), String::from_utf8_lossy(&o.stderr));
    assert!(out(&o).contains("학생 240명"), "{}", out(&o));
    let o = run(&["exam-bound", &p("exam.json"), "--json"]);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    assert_eq!(line(&o).get("students"), Some(&Value::Int(240)));
    let o = run(&["exam-solve", &p("exam.json"), "--polls", "20000", "-o", &p("tt.json"), "--json"]);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    let j = line(&o);
    assert_eq!(j.get("findings"), Some(&Value::Arr(vec![])));
    let o = run(&["exam-check", &p("exam.json"), &p("tt.json")]);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    assert!(out(&o).contains("모든 조건을 지켰어요"), "{}", out(&o));
    // Two grades as one week: the 2학년 week and a 3학년 one with the same courses and other
    // students (학번 3xxxx): one paper per grade for each course, the week solves for both.
    let exam2 = std::fs::read_to_string(p("exam.json")).unwrap();
    std::fs::write(p("exam3.json"), exam2.replace("\"id\":\"2", "\"id\":\"3")).unwrap();
    let o = run(&["exam-merge", &p("exam.json"), &p("exam3.json"), "--title", "전교 기말고사", "-o", &p("all.json")]);
    assert_eq!(o.status.code(), Some(0), "{}{}", out(&o), String::from_utf8_lossy(&o.stderr));
    assert!(out(&o).contains("학생 480명"), "{}", out(&o));
    let one = json::parse(&exam2).unwrap();
    let Some(Value::Arr(papers)) = one.get("exams") else { panic!("{exam2}") };
    assert_eq!(out(&o).matches("(학년마다 따로 보는 시험)").count(), 2 * papers.len(), "{}", out(&o));
    let all = json::parse(&std::fs::read_to_string(p("all.json")).unwrap()).unwrap();
    assert_eq!(all.get("title"), Some(&Value::Str(String::from("전교 기말고사"))));
    let o = run(&["exam-solve", &p("all.json"), "--polls", "20000", "-o", &p("all-tt.json"), "--json"]);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    // in the proctor app's timetable each grade's column has its exams by their own names
    let o = run(&["exam-proctor", &p("all.json"), &p("all-tt.json"), "-o", &p("전교감독.xlsx")]);
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    let sheets = blockplan::table::xlsx_sheets(&std::fs::read(p("전교감독.xlsx")).unwrap()).unwrap();
    let tt = &sheets[0].1;
    assert_eq!(tt[0][4..], ["2학년", "3학년"]);
    let cells: Vec<&str> =
        tt[1..].iter().flat_map(|r| r[4..].iter().map(String::as_str)).filter(|c| !c.is_empty()).collect();
    assert!(!cells.is_empty() && cells.iter().all(|c| !c.contains("학년)")), "{cells:?}");
    let o = run(&["exam-merge", &p("exam.json"), &p("exam3.json"), "--json"]);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    assert_eq!(line(&o).get("input").and_then(|x| if let Value::Arr(a) = x { Some(a.len()) } else { None }), Some(2));
    // one file is no merge; a week of other days is refused in words
    assert_eq!(run(&["exam-merge", &p("exam.json")]).status.code(), Some(2));
    assert_eq!(run(&["exam-draft", &p("p.json"), "--shared", "문학"]).status.code(), Some(2));
    std::fs::write(p("exam-other.json"), exam2.replace("\"name\":\"1일차\"", "\"name\":\"월요일\"")).unwrap();
    let o = run(&["exam-merge", &p("exam.json"), &p("exam-other.json")]);
    assert_eq!(o.status.code(), Some(1), "{}", out(&o));
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("시험 날이 다른 주간과 달라요"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    // 1학년 from its list of students, every student sitting the common exams, merged too.
    let mut roster = String::from("학번,이름,비고\n");
    for c in 1..=8 {
        for n in 1..=30 {
            roster.push_str(&format!("1{c:02}{n:02},학생{c}-{n},\n"));
        }
    }
    std::fs::write(p("1학년.csv"), &roster).unwrap();
    let o = run(&[
        "exam-roster",
        &p("1학년.csv"),
        "--common",
        "공통국어1,공통수학1,공통영어1,한국사1",
        "--days",
        "7",
        "-o",
        &p("exam1.json"),
    ]);
    assert_eq!(o.status.code(), Some(0), "{}{}", out(&o), String::from_utf8_lossy(&o.stderr));
    assert!(out(&o).contains("학생 240명 (1번째 줄이 머리글, 학번 A열, 이름 B열)"), "{}", out(&o));
    assert!(out(&o).contains("공통수학1 240명"), "{}", out(&o));
    let o = run(&["exam-roster", &p("1학년.csv"), "--common", "공통국어1", "--json"]);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    assert_eq!(line(&o).get("roster").and_then(|r| r.get("grade")), Some(&Value::Int(1)));
    assert_eq!(run(&["exam-roster", &p("1학년.csv")]).status.code(), Some(2), "needs --common");
    assert_eq!(run(&["exam-roster", &p("1학년.csv"), "--common", "국어", "--skip", "x"]).status.code(), Some(2));
    let o = run(&["exam-merge", &p("exam1.json"), &p("exam.json"), &p("exam3.json"), "-o", &p("all3.json")]);
    assert_eq!(o.status.code(), Some(0), "{}{}", out(&o), String::from_utf8_lossy(&o.stderr));
    assert!(out(&o).contains("학생 720명"), "{}", out(&o));
    let o = run(&["exam-solve", &p("all3.json"), "--polls", "20000", "-o", &p("tt3.json"), "--json"]);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    let o = run(&["exam-xlsx", &p("exam.json"), &p("tt.json"), "-o", &p("고사.xlsx"), "--title", "1학기 기말고사"]);
    assert_eq!(o.status.code(), Some(0));
    let sheets = blockplan::table::xlsx_sheets(&std::fs::read(p("고사.xlsx")).unwrap()).unwrap();
    assert_eq!(sheets.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), blockplan::export::EXAM_SHEETS);
    assert_eq!(sheets[0].1[0][0], "1학기 기말고사");
    // The workbook for the proctor app: the dates of the school days from the first.
    let o = run(&[
        "exam-proctor",
        &p("exam.json"),
        &p("tt.json"),
        "--first-day",
        "2027-07-06",
        "--title",
        "1학기 기말고사",
        "-o",
        &p("감독.xlsx"),
    ]);
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(String::from_utf8_lossy(&o.stderr).contains("고사실 8곳"), "{}", String::from_utf8_lossy(&o.stderr));
    let sheets = blockplan::table::xlsx_sheets(&std::fs::read(p("감독.xlsx")).unwrap()).unwrap();
    assert_eq!(sheets.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), blockplan::export::PROCTOR_SHEETS);
    assert_eq!(sheets[0].1[0][..5], ["날짜", "교시", "시작", "끝", "2학년"]);
    let dates = blockplan::exam::weekdays_from("2027-07-06", 7).unwrap();
    assert!(sheets[0].1[1..].iter().all(|r| dates.contains(&r[0])), "{:?}", sheets[0].1);
    assert_eq!(sheets[2].1.len(), 1 + 8, "a room for each of the 8 classes");
    assert_eq!(
        sheets[3].1[0],
        ["이름", "자녀 반", "올 수 있는 날짜·교시", "횟수", "비고"],
        "parents who help, to fill"
    );
    assert!(sheets[4].1[0][0].contains("1학기 기말고사"));
    // without a file name: the exam week's title's
    let exam = json::parse(&std::fs::read_to_string(p("exam.json")).unwrap()).unwrap();
    let Some(Value::Str(title)) = exam.get("title") else { panic!("the exam week has a title") };
    let o = bin().current_dir(&d).args(["exam-proctor", "exam.json", "tt.json"]).output().unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(d.join(format!("{title} 감독 배정 양식.xlsx")).exists(), "{}", String::from_utf8_lossy(&o.stderr));
    // a date that is not one: bad input (1); the option elsewhere, or --json: usage (2)
    let o = run(&["exam-proctor", &p("exam.json"), &p("tt.json"), "--first-day", "2027-02-30", "-o", &p("x.xlsx")]);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("2027-02-30"), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(run(&["exam-xlsx", &p("exam.json"), &p("tt.json"), "--first-day", "2027-07-06"]).status.code(), Some(2));
    assert_eq!(run(&["exam-proctor", &p("exam.json"), &p("tt.json"), "--json"]).status.code(), Some(2));
    // Two exams moved into one period by hand: a clash (exit 1), one finding.
    let tt = std::fs::read_to_string(p("tt.json")).unwrap();
    let v = json::parse(&tt).unwrap();
    let Some(Value::Arr(list)) = v.get("exams") else { panic!("{tt}") };
    let first = (list[0].get("day").cloned().unwrap(), list[0].get("period").cloned().unwrap());
    let moved: Vec<Value> = list
        .iter()
        .map(|x| {
            let Value::Obj(f) = x else { panic!() };
            let mut f = f.clone();
            for (k, v) in f.iter_mut() {
                if k == "day" {
                    *v = first.0.clone();
                }
                if k == "period" {
                    *v = first.1.clone();
                }
            }
            Value::Obj(f)
        })
        .collect();
    std::fs::write(p("one.json"), json::to_string(&json::obj([("exams", Value::Arr(moved))]))).unwrap();
    let o = run(&["exam-check", &p("exam.json"), &p("one.json"), "--json"]);
    assert_eq!(o.status.code(), Some(1));
    let Some(Value::Arr(fs)) = line(&o).get("findings").cloned() else { panic!() };
    assert!(!fs.is_empty() && fs.iter().all(|f| f.get("rule") == Some(&json::s("blockplan/exam-rule"))));
    // The rooms of that week (고사실 배정), in the students' eight classrooms: one room for
    // the week, written and checked again; a room for each period, no more proctors; a
    // student moved into their own classroom by hand (exit 1, one finding); too few seats
    // (exit 1, why); the timetable with the clash refused.
    let o = run(&["exam-rooms", &p("exam.json"), &p("tt.json"), "--polls", "300", "-o", &p("seat.json")]);
    assert_eq!(o.status.code(), Some(0), "{}{}", out(&o), String::from_utf8_lossy(&o.stderr));
    assert!(out(&o).contains("2-8 (좌석 30): 학생 30명"), "{}", out(&o));
    let o = run(&["exam-rooms-check", &p("exam.json"), &p("tt.json"), &p("seat.json"), "--json"]);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    let j = line(&o);
    assert_eq!(j.get("findings"), Some(&Value::Arr(vec![])));
    // the workbook with the seating: rolls and envelopes by exam room
    let o = run(&["exam-xlsx", &p("exam.json"), &p("tt.json"), "--seating", &p("seat.json"), "-o", &p("고사실.xlsx")]);
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    let sheets = blockplan::table::xlsx_sheets(&std::fs::read(p("고사실.xlsx")).unwrap()).unwrap();
    assert_eq!(sheets.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), blockplan::export::SEATED_SHEETS);
    assert_eq!(sheets[2].1[0][2..4], ["고사실", "좌석"]);
    // and the proctor app's workbook: the rooms period by period
    let o = run(&[
        "exam-proctor",
        &p("exam.json"),
        &p("tt.json"),
        "--seating",
        &p("seat.json"),
        "--first-day",
        "2027-07-06",
        "-o",
        &p("감독-고사실.xlsx"),
    ]);
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("교시별 고사실 사용"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let sheets = blockplan::table::xlsx_sheets(&std::fs::read(p("감독-고사실.xlsx")).unwrap()).unwrap();
    assert_eq!(sheets.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), blockplan::export::SEATED_PROCTOR_SHEETS);
    assert_eq!(sheets[2].1[0][..5], ["날짜", "교시", "고사실", "정감독", "부감독"]);
    assert!(sheets[2].1[1..].iter().all(|r| r[3] == "1"), "a 정감독 in every room in use");
    // and the seat charts to print, a chart a room, as the op makes them
    let o = run(&[
        "exam-seatmap",
        &p("exam.json"),
        &p("tt.json"),
        "--seating",
        &p("seat.json"),
        "--columns",
        "5",
        "--title",
        "기말고사",
        "-o",
        &p("자리.html"),
    ]);
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(0), "{err}");
    assert!(err.contains("(고사실 8곳, 배치도 8장, 학생 240명, 5분단)"), "{err}");
    let Ok(Value::Obj(mut f)) = json::parse(&std::fs::read_to_string(p("tt.json")).unwrap()) else { panic!() };
    f.push((String::from("title"), json::s("기말고사")));
    f.push((String::from("columns"), Value::Int(5)));
    f.push((String::from("seating"), json::parse(&std::fs::read_to_string(p("seat.json")).unwrap()).unwrap()));
    let exam = std::fs::read_to_string(p("exam.json")).unwrap();
    let (meta, bytes) = blockplan::ops::exam_seatmap_op(&exam, &json::to_string(&Value::Obj(f))).unwrap();
    assert_eq!(std::fs::read(p("자리.html")).unwrap(), bytes);
    assert_eq!(json::parse(&meta).unwrap().get("filename"), Some(&json::s("기말고사 좌석 배치도.html")));
    // each student's slip with the room and seat, as the op makes it; and without a seating
    let o = run(&["exam-slips", &p("exam.json"), &p("tt.json"), "--seating", &p("seat.json"), "-o", &p("안내.html")]);
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(0), "{err}");
    assert!(err.contains("(학생 240명, 8개 반, ") && err.contains("장, 한 장에 "), "{err}");
    let Ok(Value::Obj(mut f)) = json::parse(&std::fs::read_to_string(p("tt.json")).unwrap()) else { panic!() };
    f.push((String::from("seating"), json::parse(&std::fs::read_to_string(p("seat.json")).unwrap()).unwrap()));
    let (meta, bytes) = blockplan::ops::exam_slips_op(&exam, &json::to_string(&Value::Obj(f))).unwrap();
    assert_eq!(std::fs::read(p("안내.html")).unwrap(), bytes);
    assert_eq!(json::parse(&meta).unwrap().get("mode"), Some(&json::s("fixed")));
    let o = bin().current_dir(&d).args(["exam-slips", "exam.json", "tt.json", "--title", "기말고사"]).output().unwrap();
    assert_eq!(o.status.code(), Some(0), "{}", String::from_utf8_lossy(&o.stderr));
    let made = std::fs::read_to_string(p("기말고사 개인별 시험 안내.html")).unwrap();
    assert!(made.contains("<title>기말고사 개인별 시험 안내</title>") && !made.contains("class=\"at\""));
    for args in [
        &["exam-seatmap", &p("exam.json"), &p("tt.json")][..],
        &["exam-seatmap", &p("exam.json"), &p("tt.json"), "--seating", &p("seat.json"), "--columns", "0"],
        &["exam-seatmap", &p("exam.json"), &p("tt.json"), "--seating", &p("seat.json"), "--json"],
        &["exam-check", &p("exam.json"), &p("tt.json"), "--columns", "6"],
        &["exam-slips", &p("exam.json"), &p("tt.json"), "--json"],
        &["exam-slips", &p("exam.json"), &p("tt.json"), "--columns", "5"],
        &["exam-slips", &p("exam.json")],
    ] {
        assert_eq!(run(args).status.code(), Some(2), "{args:?}");
    }
    std::fs::write(p("not.json"), "고사실").unwrap();
    let o = run(&["exam-xlsx", &p("exam.json"), &p("tt.json"), "--seating", &p("not.json")]);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("고사실 배정 파일이 JSON이 아니에요"));
    assert_eq!(
        run(&["exam-check", &p("exam.json"), &p("tt.json"), "--seating", &p("seat.json")]).status.code(),
        Some(2)
    );
    let fixed = j.get("result").and_then(|r| r.get("report")).and_then(|r| r.get("cost")).cloned();
    let o = run(&["exam-rooms", &p("exam.json"), &p("tt.json"), "--mode", "move", "--polls", "300", "--json"]);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    let moving = line(&o).get("cost").cloned();
    let num = |v: &Option<Value>| if let Some(Value::Int(n)) = v { *n } else { panic!("{v:?}") };
    assert!(num(&moving) <= num(&fixed), "{moving:?} {fixed:?}");
    let seat = std::fs::read_to_string(p("seat.json")).unwrap();
    let Ok(Value::Obj(mut f)) = json::parse(&seat) else { panic!("{seat}") };
    for (k, v) in f.iter_mut() {
        if k == "students" {
            let Value::Arr(list) = v else { panic!() };
            let Value::Obj(first) = &mut list[0] else { panic!() };
            let id = first
                .iter()
                .find(|x| x.0 == "id")
                .and_then(|x| if let Value::Str(s) = &x.1 { Some(s.clone()) } else { None })
                .unwrap();
            for x in first.iter_mut() {
                if x.0 == "room" {
                    x.1 = json::s(&blockplan::export::homeroom(&id));
                }
            }
        }
    }
    std::fs::write(p("own.json"), json::to_string(&Value::Obj(f))).unwrap();
    let o = run(&["exam-rooms-check", &p("exam.json"), &p("tt.json"), &p("own.json"), "--json"]);
    assert_eq!(o.status.code(), Some(1), "{}", out(&o));
    let Some(Value::Arr(fs)) = line(&o).get("findings").cloned() else { panic!() };
    assert!(!fs.is_empty() && fs.iter().all(|f| f.get("rule") == Some(&json::s("blockplan/seat-rule"))), "{fs:?}");
    std::fs::write(p("rooms.txt"), "시청각실 100\n강당 120\n").unwrap();
    let o = run(&["exam-rooms", &p("exam.json"), &p("tt.json"), "--rooms", &p("rooms.txt")]);
    assert_eq!(o.status.code(), Some(1), "{}", out(&o));
    assert!(out(&o).contains("앉을 학생은 240명인데 좌석은 220개예요"), "{}", out(&o));
    let o = run(&["exam-rooms", &p("exam.json"), &p("one.json")]);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("같은 교시"), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(run(&["exam-rooms", &p("exam.json"), &p("tt.json"), "--mode", "sideways"]).status.code(), Some(2));
    assert_eq!(run(&["exam-solve", &p("exam.json"), "--own-room"]).status.code(), Some(2));
    assert_eq!(run(&["exam-rooms", &p("exam.json"), &p("tt.json"), "--periods", "3"]).status.code(), Some(2));
    // Two days of one period for five exams each: no timetable, said before solving.
    let o = run(&[
        "exam-draft",
        &p("p.json"),
        &p("plan.json"),
        "--days",
        "월,화",
        "--periods",
        "1",
        "-o",
        &p("short.json"),
    ]);
    assert_eq!(o.status.code(), Some(1), "{}", out(&o));
    assert!(out(&o).contains("시간표가 없어요"), "{}", out(&o));
    let o = run(&["exam-solve", &p("short.json"), "--polls", "2000", "--json"]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(line(&o).get("status"), Some(&json::s("noplan")));
    // 공통과목 everyone sits, from the registration: their own exams, all 240 takers each.
    let o = run(&["exam-draft", &p("p.json"), "--common", "문학, 영어Ⅰ", "--days", "8", "--json"]);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    let Some(Value::Arr(exams)) = line(&o).get("exams").cloned() else { panic!("{}", out(&o)) };
    for name in ["문학", "영어Ⅰ"] {
        let x = exams.iter().find(|x| x.get("id") == Some(&json::s(name))).unwrap();
        assert_eq!(x.get("takers"), Some(&Value::Int(240)));
    }
    assert_eq!(run(&["exam-draft", &p("p.json"), "--seconds", "3"]).status.code(), Some(2));
    assert_eq!(run(&["exam-solve", &p("exam.json"), "--days", "3"]).status.code(), Some(2));
    assert_eq!(run(&["exam-bound", &p("exam.json"), "--common", "문학"]).status.code(), Some(2));

    // Too few blocks: choices left out (exit 1), each a finding; no time at all: the first
    // plan, made without search (exit 1), or with none, exit 3.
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
    let o = run(&["solve", &p("four.json"), "--polls", "1", "--json"]);
    assert_eq!(o.status.code(), Some(1));
    // (it leaves out one choice of each student, which the bound says no plan beats)
    assert_eq!(line(&o).get("status"), Some(&json::s("optimal")));
    std::fs::write(
        p("sizes.json"),
        r#"{"blocks":[{"id":"A","rooms":3},{"id":"B","rooms":1}],
        "courses":[{"id":"C0","min":1,"max":5,"sections":1},{"id":"C1","min":1,"max":4,"sections":1},
        {"id":"C2","min":3,"max":6,"sections":1},{"id":"C3","min":2,"max":3,"sections":{"min":1,"max":2}}],
        "students":[{"id":"S0","courses":["C0","C1","C2","C3"]},{"id":"S1","courses":["C0","C1","C2","C3"]},
        {"id":"S2","courses":["C1"]},{"id":"S3","courses":["C3"]},{"id":"S4","courses":["C0","C2"]}]}"#,
    )
    .unwrap();
    let o = run(&["solve", &p("sizes.json"), "--polls", "1"]);
    assert_eq!(o.status.code(), Some(3), "{}", out(&o));

    // What one change would buy: X's one section of 10 leaves 5 of its 15 out; a second
    // section needs a classroom where Y is not (the five take Y), one more seat takes one.
    let students: Vec<String> = (0..30)
        .map(|i| format!("{{\"id\":\"2{i:04}\",\"courses\":[\"{}\",\"Y\"]}}", if i < 15 { "X" } else { "Z" }))
        .collect();
    std::fs::write(
        p("small.json"),
        format!(
            "{{\"blocks\":[{{\"id\":\"A\",\"rooms\":2}},{{\"id\":\"B\",\"rooms\":2}}],\"courses\":[{{\"id\":\"X\",\"max\":10,\"sections\":1}},{{\"id\":\"Y\",\"max\":30}},{{\"id\":\"Z\",\"max\":30}}],\"students\":[{}]}}",
            students.join(",")
        ),
    )
    .unwrap();
    let o = run(&["solve", &p("small.json"), "--polls", "4000", "-o", &p("small-plan.json")]);
    assert_eq!(o.status.code(), Some(1), "{}", out(&o));
    let o = run(&["whatif", &p("small.json"), &p("small-plan.json"), "--polls", "2000"]);
    assert_eq!(o.status.code(), Some(1), "{}{}", out(&o), String::from_utf8_lossy(&o.stderr));
    let text = out(&o);
    assert!(text.starts_with("지금 편성: 조정 5개\n  X 반 하나 더 (1개 → 2개), "), "{text}");
    assert!(text.contains("블록 교실도 하나 더 (2개 → 3개): 조정 0개 (5개 적게). X 반 2개("), "{text}");
    assert!(text.contains("\n  X 반 정원 한 명 더 (10명 → 11명): 조정 4개 (1개 적게). 11명인 X 반 1개\n"), "{text}");
    assert!(String::from_utf8_lossy(&o.stderr).contains("1/4 설정 그대로"), "{}", String::from_utf8_lossy(&o.stderr));
    let o = run(&["whatif", &p("small.json"), &p("small-plan.json"), "--polls", "2000", "--json"]);
    assert_eq!(o.status.code(), Some(1));
    let j = line(&o);
    let Some(Value::Arr(fs)) = j.get("findings") else { panic!() };
    assert_eq!(fs.len(), 2);
    assert!(fs.iter().all(|f| f.get("rule") == Some(&json::s("blockplan/what-if"))));
    let Some(Value::Arr(trials)) = j.get("trials") else { panic!() };
    assert!(matches!(trials[0].get("plan"), Some(Value::Obj(_))));
    assert_eq!(trials[0].get("cost"), Some(&Value::Int(0)));
    // the trial's plan is one of the project with its edit made
    let mut pj = json::parse(&std::fs::read_to_string(p("small.json")).unwrap()).unwrap();
    let Some(Value::Arr(edit)) = trials[0].get("edit") else { panic!() };
    for part in edit {
        let Some(Value::Obj(set)) = part.get("set") else { panic!() };
        let (list, id) = match (part.get("course"), part.get("block")) {
            (Some(Value::Str(c)), _) => ("courses", c.clone()),
            (_, Some(Value::Str(b))) => ("blocks", b.clone()),
            _ => panic!(),
        };
        let e = blockplan::whatif::Edit { parts: vec![blockplan::whatif::Part { list, id, set: set.clone() }] };
        pj = blockplan::whatif::apply(&pj, &e);
    }
    std::fs::write(p("small2.json"), json::to_string(&pj)).unwrap();
    std::fs::write(p("small2-plan.json"), json::to_string(trials[0].get("plan").unwrap())).unwrap();
    let o = run(&["check", &p("small2.json"), &p("small2-plan.json")]);
    assert_eq!(o.status.code(), Some(0), "{}", out(&o));
    assert_eq!(run(&["whatif", &p("small.json"), &p("small-plan.json"), "-o", &p("x.json")]).status.code(), Some(2));
    assert_eq!(run(&["whatif", &p("small.json")]).status.code(), Some(2));
    assert_eq!(
        run(&["whatif", &p("small.json"), &p("small-plan.json"), "--start", &p("small-plan.json")]).status.code(),
        Some(2)
    );
    let o = run(&["whatif", &p("small.json"), &p("small.json"), "--json"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(line(&o).get("error").is_some());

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
