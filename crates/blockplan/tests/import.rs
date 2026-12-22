//! Registration files in every shape and format come in as the same students and choices.

mod common;

use blockplan::import::{Group, Layout, Registration, import, pick_of};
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

/// 선택군 labels over the course names, the three ways school sheets lay them out (the
/// labels in the header row with the names under it, 학번 and 이름 merged down over both;
/// the header row written again under the labels; the labels in a row over the header row),
/// in every file kind: the same students and choices, the 합계 column left out, the groups
/// and how many each says to pick, and the students who picked otherwise word for word.
/// Tables that only look like it read as before.
#[test]
fn groups_over_course_names() {
    for (label, want) in [
        ("1군(택1)", Some((1, 1))),
        ("B군 택 2", Some((2, 2))),
        ("탐구 택1~2", Some((1, 2))),
        ("다음 중 2과목 선택", Some((2, 2))),
        ("과학 1-2과목", Some((1, 2))),
        ("택일", Some((1, 1))),
        ("3학년 2과목", Some((2, 2))),
        ("선택1", None),
        ("선택군 A", None),
        ("A군", None),
        ("택0", None),
        ("2학기", None),
    ] {
        assert_eq!(pick_of(label), want, "{label}");
    }

    let kids = kids(3, 90, 5);
    let cs = chosen(&kids);
    assert!(cs.len() >= 14, "{}", cs.len());
    let spans = [
        ("1군(택1)", 0..4, Some((1, 1))),
        ("2군 택2", 4..9, Some((2, 2))),
        ("과학 1~2과목", 9..13, Some((1, 2))),
        ("교양", 13..cs.len(), None),
    ];
    let labels: Vec<String> = (0..cs.len())
        .map(|i| spans.iter().find(|x| x.1.start == i).map_or(String::new(), |x| x.0.to_string()))
        .collect();
    let names: Vec<String> = cs.iter().map(|c| c.to_string()).collect();
    let row = |who: &[&str], mid: &[String], tail: &str| -> Vec<String> {
        who.iter().map(|x| x.to_string()).chain(mid.iter().cloned()).chain([tail.to_string()]).collect()
    };
    let with_kids = |mut rows: Vec<Vec<String>>| {
        for k in &kids {
            let marks: Vec<String> =
                cs.iter().map(|c| if k.courses.contains(c) { String::from("O") } else { String::new() }).collect();
            rows.push(row(&[&k.id(), &k.name], &marks, &k.courses.len().to_string()));
        }
        rows
    };
    let groups: Vec<Group> = spans
        .iter()
        .map(|(name, r, pick)| Group {
            name: name.to_string(),
            pick: *pick,
            courses: cs[r.clone()].iter().map(|c| c.to_string()).collect(),
        })
        .collect();
    // who picked other than a group says, worked out from the made-up students
    let mut off_words = Vec::new();
    for g in &groups {
        let Some((lo, hi)) = g.pick else { continue };
        let off: Vec<(String, usize)> = kids
            .iter()
            .map(|k| (k.id(), k.courses.iter().filter(|c| g.courses.iter().any(|x| x == *c)).count()))
            .filter(|&(_, n)| n < lo as usize || n > hi as usize)
            .collect();
        assert!(off.len() > 5, "{} off in {}", off.len(), g.name);
        let want = if lo == hi { format!("{lo}과목") } else { format!("{lo}~{hi}과목") };
        let list: Vec<String> = off.iter().take(5).map(|(id, n)| format!("{id}({n}과목)")).collect();
        off_words.push(format!(
            "선택군 '{}'에서 {want}이 아닌 학생 {}명: {} 외 {}명",
            g.name,
            off.len(),
            list.join(", "),
            off.len() - 5
        ));
    }
    assert_eq!(off_words.len(), 3);
    let title = vec![String::from("2027학년도 2학년 수강신청 결과")];
    let shapes = [
        // the labels in the header row, the names under it (학번, 이름 and 합계 merged down)
        (
            "below",
            with_kids(vec![title.clone(), row(&["학번", "이름"], &labels, "합계"), row(&["", ""], &names, "")]),
            (1, 2, 1),
        ),
        // the header row written again under the labels
        (
            "again",
            with_kids(vec![row(&["학번", "이름"], &labels, "합계"), row(&["학번", "이름"], &names, "합계")]),
            (0, 1, 0),
        ),
        // the labels over the header row
        (
            "over",
            with_kids(vec![title.clone(), row(&["", ""], &labels, ""), row(&["학번", "이름"], &names, "합계")]),
            (2, 2, 1),
        ),
    ];
    for (shape, rows, (header, course_row, group_row)) in &shapes {
        for (kind, bytes) in [
            ("csv", csv(rows).into_bytes()),
            ("cp949", cp949(&csv(rows))),
            ("xlsx", xlsx(rows)),
            ("biff8", biff_xls(rows)),
            ("html", html_xls(rows)),
            ("xml2003", xml2003_xls(rows)),
        ] {
            let (_, reg) = read(&bytes);
            let at = format!("{shape} {kind}");
            assert_eq!(reg.layout, Layout::Marks, "{at}");
            assert_eq!((reg.header, reg.course_row, reg.group_row), (*header, *course_row, Some(*group_row)), "{at}");
            assert_eq!(reg.data_cols, (2..2 + cs.len()).collect::<Vec<_>>(), "{at}: 합계 is no course");
            same(&reg, &kids, true);
            assert_eq!(reg.groups, groups, "{at}");
            assert_eq!(reg.warnings, off_words, "{at}");
        }
    }
    // the JSON the page reads: rows counted from 1, each group's count to pick
    let j = blockmodel::json::parse(&blockplan::ops::import_op(csv(&shapes[0].1).as_bytes(), "{}").unwrap()).unwrap();
    let r = j.get("registration").unwrap();
    assert_eq!(blockmodel::json::to_string(r.get("header_row").unwrap()), "2");
    assert_eq!(blockmodel::json::to_string(r.get("course_row").unwrap()), "3");
    assert_eq!(blockmodel::json::to_string(r.get("group_row").unwrap()), "2");
    assert_eq!(
        blockmodel::json::to_string(r.get("groups").unwrap()).matches("\"pick\":[1,1]").count(),
        1,
        "{}",
        blockmodel::json::to_string(r.get("groups").unwrap())
    );
    assert!(blockmodel::json::to_string(r.get("groups").unwrap()).contains("\"name\":\"교양\",\"pick\":null"));
    // one label over every course that says how many: kept; everyone picked five
    let all = vec![
        row(
            &["학번", "이름"],
            &[vec![String::from("선택 과목 (택5)")], vec![String::new(); cs.len() - 1]].concat(),
            "",
        ),
        row(&["", ""], &names, ""),
    ];
    let (_, reg) = read(csv(&with_kids(all)).as_bytes());
    assert_eq!(reg.groups.len(), 1);
    assert_eq!((reg.groups[0].pick, reg.groups[0].courses.len(), reg.course_row), (Some((5, 5)), cs.len(), 1));
    assert!(reg.warnings.is_empty(), "{:?}", reg.warnings);
    same(&reg, &kids, true);

    // Look-alikes. Course names in the cells, a row without 학번 under the header: names.
    let mut rows = names_rows(&kids[..20]);
    rows.insert(1, row(&["", ""], &names[..5], ""));
    let (_, reg) = read(csv(&rows).as_bytes());
    assert_eq!((reg.layout, reg.course_row, reg.group_row), (Layout::Names, 0, None));
    same(&reg, &kids[..20], true);
    // a row of course codes under the course names: a row without a student
    let codes: Vec<String> = (0..cs.len()).map(|i| format!("{}", 1101 + i)).collect();
    let rows = with_kids(vec![row(&["학번", "이름"], &names, ""), row(&["", ""], &codes, "")]);
    let (_, reg) = read(csv(&rows).as_bytes());
    assert_eq!((reg.layout, reg.course_row, reg.group_row), (Layout::Marks, 0, None));
    assert!(reg.groups.is_empty());
    same(&reg, &kids, true);
    // one title over the courses that says no count: no groups
    let rows = with_kids(vec![row(&["", "", "2학년 선택과목"], &[], ""), row(&["학번", "이름"], &names, "")]);
    let (_, reg) = read(csv(&rows).as_bytes());
    assert_eq!((reg.header, reg.course_row, reg.group_row), (1, 1, None));
    assert!(reg.groups.is_empty() && reg.warnings.is_empty(), "{:?}", reg.warnings);
    same(&reg, &kids, true);
}
