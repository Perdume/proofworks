//! Registration files in every shape and format come in as the same students and choices.

mod common;

use blockplan::import::{Layout, Registration, import};
use blockplan::project::{self, DraftOptions};
use blockplan::table;
use common::*;

/// The registration matches the made-up students: same ids (or names), same choices.
fn same(reg: &Registration, kids: &[Kid], by_id: bool) {
    assert_eq!(reg.students.len(), kids.len(), "students");
    for (s, k) in reg.students.iter().zip(kids) {
        let want = if by_id { k.id() } else { k.name.clone() };
        assert_eq!(s.id, want);
        let mut got: Vec<&str> = s.courses.iter().map(String::as_str).collect();
        let mut exp: Vec<&str> = k.courses.clone();
        got.sort_unstable();
        exp.sort_unstable();
        assert_eq!(got, exp, "choices of {}", s.id);
    }
    for c in &reg.courses {
        let n = kids.iter().filter(|k| k.courses.contains(&c.name.as_str())).count();
        assert_eq!(c.count, n, "count of {}", c.name);
    }
    assert!(reg.courses.windows(2).all(|w| w[0].count >= w[1].count), "most chosen first");
}

fn read(bytes: &[u8]) -> (table::Table, Registration) {
    let t = table::read(bytes).unwrap();
    let r = import(&t.rows).unwrap();
    (t, r)
}

#[test]
fn marks_csv_cp949() {
    let kids = kids(1, 240, 5);
    let (t, reg) = read(&cp949(&csv(&marks_rows(&kids, "O"))));
    assert_eq!(t.format, "csv");
    assert_eq!(t.encoding, "cp949");
    assert_eq!(reg.layout, Layout::Marks);
    assert_eq!(reg.header, 1, "title row first (the blank row is dropped)");
    assert_eq!(reg.id_cols, vec![0, 1, 2], "학년·반·번호");
    same(&reg, &kids, true);
    // Other marks people use.
    for mark in ["○", "V", "✓", "1", "신청"] {
        let (_, reg) = read(csv(&marks_rows(&kids[..30], mark)).as_bytes());
        assert_eq!(reg.layout, Layout::Marks, "{mark}");
        same(&reg, &kids[..30], true);
    }
}

#[test]
fn names_xlsx() {
    let kids = kids(2, 240, 6);
    let (t, reg) = read(&xlsx(&names_rows(&kids)));
    assert_eq!(t.format, "xlsx");
    assert_eq!(t.sheet, "수강신청");
    assert_eq!(reg.layout, Layout::Names);
    assert_eq!(reg.id_cols, vec![0]);
    assert_eq!(reg.name_col, Some(1));
    assert!(!reg.data_cols.contains(&8), "비고 is not a choice column");
    same(&reg, &kids, true);
    assert_eq!(reg.students[0].name, kids[0].name);
}

#[test]
fn rows_tsv_pasted() {
    let kids = kids(3, 90, 5);
    let (t, reg) = read(tsv(&long_rows(&kids)).as_bytes());
    assert_eq!(t.format, "tsv");
    assert_eq!(reg.layout, Layout::Rows);
    same(&reg, &kids, true);
}

#[test]
fn google_forms_csv() {
    let kids = kids(4, 60, 5);
    let mut rows = forms_rows(&kids);
    // A second answer from the first student (the later one wins), a spelling without
    // the space, and "없음" in an answer.
    let mut again = rows[1].clone();
    again[4] = String::from("물리학, 화학, 사회와문화, 경제, 정치");
    rows.push(again);
    rows[2][4].push_str(", 없음");
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend(csv(&rows).bytes());
    let (t, reg) = read(&bytes);
    assert_eq!(t.encoding, "utf-8");
    assert_eq!(reg.layout, Layout::Names);
    assert_eq!(reg.data_cols, vec![4], "타임스탬프 and 이메일 주소 are not choices");
    assert_eq!(reg.students.len(), 60);
    assert_eq!(reg.students[0].courses, ["물리학", "화학", "사회와 문화", "경제", "정치"]);
    assert_eq!(reg.students[1].courses.len(), 5, "없음 is not a course");
    assert!(reg.warnings.iter().any(|w| w.contains("두 번")), "{:?}", reg.warnings);
    let merged = reg.courses.iter().find(|c| c.name == "사회와 문화").unwrap();
    assert_eq!(merged.variants, ["사회와문화"]);
}

#[test]
fn old_excel_files() {
    let kids = kids(5, 120, 5);
    let rows = names_rows(&kids);
    for (kind, bytes) in [("html", html_xls(&rows)), ("xml2003", xml2003_xls(&rows)), ("biff8", biff_xls(&rows))] {
        let (t, reg) = read(&bytes);
        assert_eq!(t.format, "xls", "{kind}");
        same(&reg, &kids, true);
    }
    // The marks shape in a binary .xls.
    let (_, reg) = read(&biff_xls(&marks_rows(&kids, "O")));
    assert_eq!(reg.layout, Layout::Marks);
    same(&reg, &kids, true);
}

#[test]
fn names_only() {
    // No 학번 at all: the name names the student.
    let kids = kids(6, 40, 4);
    let mut rows = vec![vec![
        String::from("이름"),
        String::from("과목1"),
        String::from("과목2"),
        String::from("과목3"),
        String::from("과목4"),
    ]];
    let mut seen = std::collections::HashSet::new();
    let mut unique = Vec::new();
    for k in &kids {
        if seen.insert(k.name.clone()) {
            let mut r = vec![k.name.clone()];
            r.extend(k.courses.iter().map(|c| c.to_string()));
            rows.push(r);
            unique.push(k.clone());
        }
    }
    let (_, reg) = read(csv(&rows).as_bytes());
    assert!(reg.id_cols.is_empty());
    same(&reg, &unique, false);
}

#[test]
fn refused() {
    for (bytes, want) in [
        (&b""[..], "내용"),
        (&b"a,b,c\n1,2,3\n"[..], "머리글"),
        ("학번,이름\n20101,김민서\n".as_bytes(), "과목"),
        ("학번,이름,선택1\n20101,김민서,\n".as_bytes(), "고른 과목"),
    ] {
        let e = blockplan::ops::import_op(bytes, "{}").unwrap_err();
        assert!(e.contains(want), "{e}");
    }
    let e = table::read(b"PK\x03\x04broken").unwrap_err();
    assert!(e.contains("엑셀"), "{e}");
}

#[test]
fn draft_and_round_trip() {
    let kids = kids(7, 240, 5);
    let (_, reg) = read(&xlsx(&names_rows(&kids)));
    let p = project::draft(&reg, &DraftOptions { title: "2학년".into(), ..DraftOptions::default() }).unwrap();
    assert_eq!(p.model.blocks.len(), 5, "as many blocks as the most choices");
    assert_eq!(p.model.students.len(), 240);
    assert_eq!(p.names[0], kids[0].name);
    for (c, course) in p.model.courses.iter().enumerate() {
        let n = p.model.chosen_counts()[c];
        assert_eq!(course.max, Some(30));
        assert_eq!(course.max_sections, n.div_ceil(30), "{}", course.id);
    }
    let text = blockmodel::json::to_string(&project::to_value(&p));
    assert!(text.starts_with("{\"title\":\"2학년\""), "{}", &text[..40]);
    let back = project::parse(&text).unwrap();
    assert_eq!(back, p);
    // What the engine works out is left out, so an edit of max (or of the blocks) is
    // followed; what a person set stays.
    assert!(!text.contains("\"sections\"") && !text.contains("\"per_block\"") && !text.contains("\"blocks\":[\"A\""));
    let edited =
        text.replace("\"max\":30", "\"max\":20").replacen("{\"id\":\"A\"}", "{\"id\":\"A\"},{\"id\":\"F\"}", 1);
    let e = project::parse(&edited).unwrap();
    for (c, course) in e.model.courses.iter().enumerate() {
        assert_eq!(course.max_sections, e.model.chosen_counts()[c].div_ceil(20), "{}", course.id);
        assert_eq!(course.blocks.len(), 6, "{} goes in the new block too", course.id);
    }
    let mut set = p.clone();
    set.model.courses[0].blocks = vec![1];
    set.model.courses[0].min_sections = 1;
    set.model.courses[1].per_block = 1;
    let back = project::parse(&blockmodel::json::to_string(&project::to_value(&set))).unwrap();
    assert_eq!(back, set);
    // Options from the page.
    let o = blockplan::ops::draft_options(
        &blockmodel::json::parse(r#"{"blocks": 7, "rooms": 9, "max": null, "min": "5", "title": " 가 "}"#).unwrap(),
    );
    assert_eq!(o, DraftOptions { blocks: Some(7), rooms: Some(9), max: None, min: 5, title: "가".into() });
    let p = project::draft(&reg, &o).unwrap();
    assert!(p.model.blocks.iter().all(|b| b.rooms == Some(9)));
    assert!(p.model.courses.iter().all(|c| c.max.is_none() && c.min == 5 && c.max_sections == 1));
}
