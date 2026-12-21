//! The JSON operations the page uses, end to end: a registration file in, a plan, a hand
//! edit re-checked, the workbook out and read back.

mod common;

use blockmodel::json::{self, Value};
use blockplan::export::SHEETS;
use blockplan::ops::{bound_op, check_op, exam_merge_op, import_op, solve_op, wcnf_op, xlsx_op};
use blockplan::table;
use common::*;

fn parse(s: &str) -> Value {
    json::parse(s).unwrap()
}

fn get<'a>(v: &'a Value, path: &[&str]) -> &'a Value {
    path.iter().fold(v, |v, k| v.get(k).unwrap_or_else(|| panic!("no {k} in {}", json::to_string(v))))
}

fn int(v: &Value, path: &[&str]) -> i64 {
    match get(v, path) {
        Value::Int(n) => *n,
        x => panic!("{path:?} is {x:?}"),
    }
}

fn arr<'a>(v: &'a Value, path: &[&str]) -> &'a [Value] {
    match get(v, path) {
        Value::Arr(a) => a,
        x => panic!("{path:?} is {x:?}"),
    }
}

fn text<'a>(v: &'a Value, path: &[&str]) -> &'a str {
    match get(v, path) {
        Value::Str(s) => s,
        x => panic!("{path:?} is {x:?}"),
    }
}

#[test]
fn file_to_workbook() {
    let kids = kids(31, 240, 5);
    let file = xlsx(&names_rows(&kids));
    let imported =
        parse(&import_op(&file, r#"{"blocks": 6, "rooms": 10, "max": 28, "min": 5, "title": "2학년 선택"}"#).unwrap());
    assert_eq!(int(&imported, &["registration", "students"]), 240);
    assert_eq!(text(&imported, &["registration", "layout"]), "names");
    assert_eq!(arr(&imported, &["registration", "id_columns"]), [json::s("A")]);
    assert_eq!(arr(&imported, &["table", "preview"]).len(), 6);
    let project = json::to_string(get(&imported, &["project"]));
    assert_eq!(text(&imported, &["project", "title"]), "2학년 선택");

    let overview = parse(&bound_op(&project).unwrap());
    assert_eq!(int(&overview, &["students"]), 240);
    assert_eq!(int(&overview, &["blocks"]), 6);
    assert_eq!(arr(&overview, &["courses"]).len(), arr(&imported, &["registration", "courses"]).len());

    let mut costs = Vec::new();
    let solved = parse(
        &solve_op(&project, r#"{"polls": 40000}"#, &mut || 0.0, &mut |p| {
            let v = parse(p);
            let dropped = arr(&v, &["plan", "dropped"]).len() as i64;
            assert_eq!(int(&v, &["cost"]), dropped);
            costs.push(dropped);
        })
        .unwrap(),
    );
    assert!(costs.windows(2).all(|w| w[0] > w[1]), "{costs:?}");
    assert_eq!(costs.last(), Some(&0));
    assert_eq!(text(&solved, &["status"]), "optimal", "{}", json::to_string(&solved));
    assert_eq!(int(&solved, &["cost"]), 0);
    let result = get(&solved, &["result"]);
    assert_eq!(int(result, &["report", "cost"]), 0);
    assert!(arr(result, &["dropped"]).is_empty());
    let labels = arr(result, &["labels"]);
    let sections = arr(result, &["plan", "sections"]);
    assert_eq!(labels.len(), sections.len());
    let placed: i64 = sections.iter().map(|s| int(s, &["size"])).sum();
    assert_eq!(placed, 1200);

    // A hand edit: one student out of a section. The check finds the seat it left.
    let Value::Obj(mut plan) = get(result, &["plan"]).clone() else { panic!() };
    let student = {
        let Value::Arr(secs) = &mut plan[0].1 else { panic!() };
        let Value::Obj(sec) = &mut secs[0] else { panic!() };
        let Value::Arr(list) = &mut sec.iter_mut().find(|(k, _)| k == "students").unwrap().1 else { panic!() };
        list.pop().unwrap()
    };
    let course = text(&sections[0], &["course"]).to_string();
    plan[1].1 = Value::Arr(vec![json::obj([("student", student.clone()), ("course", json::s(&course))])]);
    let edited = json::to_string(&Value::Obj(plan));
    let checked = parse(&check_op(&project, &edited).unwrap());
    assert_eq!(int(&checked, &["report", "cost"]), 1);
    let d = &arr(&checked, &["dropped"])[0];
    assert_eq!(get(d, &["student"]), &student);
    assert!(text(d, &["advice"]).ends_with("블록에 바로 넣을 수 있어요"), "{}", text(d, &["advice"]));

    // The workbook reads back.
    let plan_text = json::to_string(get(result, &["plan"]));
    let (meta, bytes) = xlsx_op(&project, &plan_text).unwrap();
    assert_eq!(text(&parse(&meta), &["filename"]), "2학년 선택.xlsx");
    let sheets = table::xlsx_sheets(&bytes).unwrap();
    let names: Vec<&str> = sheets.iter().map(|s| s.0.as_str()).collect();
    assert_eq!(names, SHEETS);
    let rows = |i: usize| &sheets[i].1;
    assert_eq!(rows(0).len(), 2 + 6, "title, header, a row per block");
    assert_eq!(rows(1).len(), 1 + 1200, "a row per placed choice");
    assert_eq!(rows(2).len(), 1 + 240, "a row per student");
    assert_eq!(rows(2)[1][0], kids[0].id(), "학번 stays text");
    assert_eq!(rows(2)[1][1], kids[0].name);
    assert_eq!(rows(3)[1][0], "조정이 필요한 선택이 없어요");
    // Same input, same bytes; a title from the plan JSON wins.
    assert_eq!(xlsx_op(&project, &plan_text).unwrap().1, bytes);
    let titled = format!("{},\"title\":\"다른 제목\"}}", &plan_text[..plan_text.len() - 1]);
    assert_eq!(text(&parse(&xlsx_op(&project, &titled).unwrap().0), &["filename"]), "다른 제목.xlsx");

    // The edited plan's workbook lists the choice to talk over.
    let (_, bytes) = xlsx_op(&project, &edited).unwrap();
    let sheets = table::xlsx_sheets(&bytes).unwrap();
    assert_eq!(sheets[3].1.len(), 2);
    assert_eq!(sheets[3].1[1][2], course);

    let (meta, wcnf) = wcnf_op(&project).unwrap();
    let meta = parse(&meta);
    let head = String::from_utf8(wcnf).unwrap();
    assert!(head.lines().any(|l| l.starts_with("c ")) || head.starts_with('h') || head.contains(" 0\n"));
    assert!(int(&meta, &["soft"]) == 1200);
}

#[test]
fn errors_are_plain_korean() {
    assert!(bound_op("{").unwrap_err().contains("JSON"));
    assert!(bound_op(r#"{"blocks": [], "courses": [], "students": []}"#).unwrap_err().contains("블록"));
    let p = r#"{"blocks": ["A"], "courses": ["물리학"], "students": [{"id": "1", "courses": ["물리학"]}]}"#;
    let e = check_op(p, r#"{"sections": [{"course": "화학", "block": "A"}]}"#).unwrap_err();
    assert!(e.contains("화학"), "{e}");
    let e = xlsx_op(p, "[]").unwrap_err();
    assert!(e.contains("객체"), "{e}");
    let e = import_op(b"PK\x03\x04", "{}").unwrap_err();
    assert!(e.contains("엑셀"), "{e}");
}

/// `op_exam_merge`: grades' weeks in, one week out with the renames counted from 1, as a
/// list or under "weeks", a title of its own; refusals in words.
#[test]
fn exam_weeks_merge_through_json() {
    let days = r#"[{"name":"1일","periods":2},{"name":"2일","periods":2}]"#;
    let two = format!(
        r#"{{"title":"2학년","days":{days},"exams":[{{"id":"문학"}},{{"id":"기하"}}],"students":[{{"id":"20101","exams":["문학","기하"]}}]}}"#
    );
    let three = format!(
        r#"{{"title":"3학년","days":{days},"exams":[{{"id":"기하"}}],"students":[{{"id":"30101","name":"김","exams":["기하"]}}]}}"#
    );
    let j = parse(&exam_merge_op(&format!("[{two},{three}]"), "{}").unwrap());
    assert_eq!(int(&j, &["students"]), 2);
    assert_eq!(text(&j, &["exam", "title"]), "2학년");
    let ids: Vec<&str> = arr(&j, &["exam", "exams"]).iter().map(|e| text(e, &["id"])).collect();
    assert_eq!(ids, ["문학", "기하(2학년)", "기하(3학년)"]);
    let renamed: Vec<(i64, &str, &str)> =
        arr(&j, &["renamed"]).iter().map(|r| (int(r, &["week"]), text(r, &["from"]), text(r, &["to"]))).collect();
    assert_eq!(renamed, [(1, "기하", "기하(2학년)"), (2, "기하", "기하(3학년)")]);
    assert_eq!(arr(&j, &["exams"]).len(), 3, "the takers of each exam, as exam-draft gives them");
    // under "weeks", shared, with a title
    let j = parse(
        &exam_merge_op(&format!(r#"{{"weeks":[{two},{three}]}}"#), r#"{"shared":["기하"],"title":"기말고사"}"#)
            .unwrap(),
    );
    assert_eq!(arr(&j, &["exam", "exams"]).len(), 2);
    assert_eq!(text(&j, &["exam", "title"]), "기말고사");
    assert!(arr(&j, &["renamed"]).is_empty());
    // refusals
    assert!(exam_merge_op("{", "{}").unwrap_err().contains("JSON"));
    assert!(exam_merge_op("[]", "{}").unwrap_err().contains("합칠 고사 주간이 없어요"));
    assert!(exam_merge_op("3", "{}").unwrap_err().contains("목록"));
    let e = exam_merge_op(&format!("[{two},{{}}]"), "{}").unwrap_err();
    assert!(e.starts_with("2번째 고사 주간:"), "{e}");
}
