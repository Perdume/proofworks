//! The JSON operations the page uses, end to end: a registration file in, a plan, a hand
//! edit re-checked, the workbook out and read back.

mod common;

use blockmodel::json::{self, Value};
use blockplan::export::SHEETS;
use blockplan::ops::{
    bound_op, check_op, exam_draft_op, exam_merge_op, exam_roster_op, import_op, solve_op, wcnf_op, xlsx_op,
};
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
/// list or under "weeks", titled after the grades or with a title of its own; refusals in
/// words.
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
    assert_eq!(text(&j, &["exam", "title"]), "2·3학년 고사", "a school's week is titled after its grades");
    // weeks of one title keep it
    let same = three.replace(r#""title":"3학년""#, r#""title":"2학년""#);
    assert_eq!(text(&parse(&exam_merge_op(&format!("[{two},{same}]"), "{}").unwrap()), &["exam", "title"]), "2학년");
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

#[test]
fn a_grade_from_its_roster_and_the_school_in_one_draft() {
    // 1학년 from a list of students (학년·반·번호·성명 and a column that is not a course).
    let mut rows = vec![["학년", "반", "번호", "성명", "생년월일"].map(String::from).to_vec()];
    for c in 1..=2 {
        for n in 1..=3 {
            rows.push(vec![
                String::from("1"),
                c.to_string(),
                n.to_string(),
                format!("학생{c}{n}"),
                format!("2010-0{c}-1{n}"),
            ]);
        }
    }
    rows.push(["1", "2", "3", "또", ""].map(String::from).to_vec());
    let bytes = csv(&rows).into_bytes();
    let j = parse(&exam_roster_op(&bytes, r#"{"common":["공통국어1","공통수학1"," ","공통국어1"],"days":2}"#).unwrap());
    assert_eq!(int(&j, &["roster", "students"]), 6);
    assert_eq!(int(&j, &["roster", "grade"]), 1);
    assert_eq!(int(&j, &["roster", "header_row"]), 1);
    let ids: Vec<&str> = arr(&j, &["roster", "id_columns"]).iter().map(|c| text(c, &[])).collect();
    assert_eq!(ids, ["A", "B", "C"]);
    assert_eq!(text(&j, &["roster", "name_column"]), "D");
    let warn: Vec<&str> = arr(&j, &["roster", "warnings"]).iter().map(|w| text(w, &[])).collect();
    assert_eq!(warn, ["같은 학생이 두 번 나온 줄 1개는 한 번으로 셌어요"]);
    assert_eq!(text(&j, &["table", "format"]), "csv");
    assert_eq!(text(&j, &["exam", "title"]), "1학년 고사");
    assert_eq!(arr(&j, &["exam", "days"]).len(), 2);
    assert_eq!(
        json::to_string(get(&j, &["exam", "students"])),
        r#"[{"id":"10101","name":"학생11","exams":["공통국어1","공통수학1"]},{"id":"10102","name":"학생12","exams":["공통국어1","공통수학1"]},{"id":"10103","name":"학생13","exams":["공통국어1","공통수학1"]},{"id":"10201","name":"학생21","exams":["공통국어1","공통수학1"]},{"id":"10202","name":"학생22","exams":["공통국어1","공통수학1"]},{"id":"10203","name":"학생23","exams":["공통국어1","공통수학1"]}]"#
    );
    // no common exams: the students, no exams; a table without a 학번 or 이름: says so
    let bare = parse(&exam_roster_op(&bytes, "{}").unwrap());
    assert!(arr(&bare, &["exam", "exams"]).is_empty());
    assert_eq!(arr(&bare, &["exam", "students"]).len(), 6);
    assert!(exam_roster_op(b"a,b\n1,2\n", "{}").unwrap_err().contains("머리글"));
    assert!(exam_roster_op(b"", "{}").unwrap_err().contains("내용이 없어요"));

    // The 2학년 project drafts the school's week with 1학년 added: the same as the 2학년
    // draft merged with 1학년's week shaped to the same settings.
    let p = csv(&names_rows(&kids(5, 60, 3)));
    let project = json::to_string(get(&parse(&import_op(p.as_bytes(), r#"{"blocks":4}"#).unwrap()), &["project"]));
    let opts = r#"{"days":3,"periods":3,"common":["문학"]}"#;
    let own = parse(&exam_draft_op(&project, opts).unwrap());
    let grade1 = format!(
        r#"{{"week":{bare},"common":["공통국어1","공통수학1","문학"]}}"#,
        bare = json::to_string(get(&bare, &["exam"]))
    );
    let school = parse(
        &exam_draft_op(
            &project,
            &format!(r#"{{"days":3,"periods":3,"common":["문학"],"grades":[{grade1}],"shared":["문학"]}}"#),
        )
        .unwrap(),
    );
    let first3 =
        parse(&exam_roster_op(&bytes, r#"{"common":["공통국어1","공통수학1","문학"],"days":3,"periods":3}"#).unwrap());
    let merged = parse(
        &exam_merge_op(
            &format!("[{},{}]", json::to_string(get(&own, &["exam"])), json::to_string(get(&first3, &["exam"]))),
            r#"{"shared":["문학"]}"#,
        )
        .unwrap(),
    );
    assert_eq!(json::to_string(&school), json::to_string(&merged));
    // titled after its grades unless named; a name given is kept
    assert_eq!(text(&school, &["exam", "title"]), "1·2학년 고사");
    let named = parse(
        &exam_draft_op(
            &project,
            &format!(r#"{{"days":3,"common":["문학"],"grades":[{grade1}],"title":"2027학년도 1학기 기말고사"}}"#),
        )
        .unwrap(),
    );
    assert_eq!(text(&named, &["exam", "title"]), "2027학년도 1학기 기말고사");
    assert_eq!(int(&school, &["students"]), 66);
    let lit = arr(&school, &["exams"]).iter().find(|e| text(e, &["id"]) == "문학").unwrap();
    assert_eq!(int(lit, &["takers"]), 66, "one 문학 paper for both grades");
    // without "shared", 문학 is each grade's own
    let apart =
        parse(&exam_draft_op(&project, &format!(r#"{{"days":3,"common":["문학"],"grades":[{grade1}]}}"#)).unwrap());
    let renamed: Vec<(i64, &str, &str)> =
        arr(&apart, &["renamed"]).iter().map(|r| (int(r, &["week"]), text(r, &["from"]), text(r, &["to"]))).collect();
    assert_eq!(renamed, [(1, "문학", "문학(2학년)"), (2, "문학", "문학(1학년)")]);
    // a grade without its week, or a week that does not read, is named in the refusal
    let e = exam_draft_op(&project, r#"{"grades":[{"common":["국어"]}]}"#).unwrap_err();
    assert!(e.starts_with("더한 학년 1번째:"), "{e}");
    let e = exam_draft_op(&project, r#"{"grades":[{"week":{"days":[]}}]}"#).unwrap_err();
    assert!(e.starts_with("더한 학년 1번째:"), "{e}");
}
