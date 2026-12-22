//! Registration files in every shape and format come in as the same students and choices.

mod common;

use blockplan::import::{Group, Layout, Registration, import, pick_of};
use blockplan::project::{self, DraftOptions, GroupBlocks, Project, group_blocks};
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
/// What the reader is told about who picked other than a group says, worked out from the
/// made-up students (more than five off in every group with a count).
fn off_words(kids: &[Kid], groups: &[Group]) -> Vec<String> {
    let mut words = Vec::new();
    for g in groups {
        let Some((lo, hi)) = g.pick else { continue };
        let off: Vec<(String, usize)> = kids
            .iter()
            .map(|k| (k.id(), k.courses.iter().filter(|c| g.courses.iter().any(|x| x == *c)).count()))
            .filter(|&(_, n)| n < lo as usize || n > hi as usize)
            .collect();
        assert!(off.len() > 5, "{} off in {}", off.len(), g.name);
        let want = if lo == hi { format!("{lo}과목") } else { format!("{lo}~{hi}과목") };
        let list: Vec<String> = off.iter().take(5).map(|(id, n)| format!("{id}({n}과목)")).collect();
        words.push(format!(
            "선택군 '{}'에서 {want}이 아닌 학생 {}명: {} 외 {}명",
            g.name,
            off.len(),
            list.join(", "),
            off.len() - 5
        ));
    }
    words
}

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
    let off_words = off_words(&kids, &groups);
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

type Question = (&'static str, std::ops::Range<usize>, Option<(u32, u32)>);

/// A form's answers with a question per span of `cs`, each answer naming the courses the
/// student picked in it.
fn form_rows(kids: &[Kid], cs: &[&str], questions: &[Question]) -> Vec<Vec<String>> {
    let mut head = vec![String::from("타임스탬프"), String::from("학번"), String::from("이름")];
    head.extend(questions.iter().map(|q| q.0.to_string()));
    let mut rows = vec![head];
    for (i, k) in kids.iter().enumerate() {
        let mut r = vec![format!("2026. 12. {}. 오후 3:{:02}:00", 1 + i % 20, i % 60), k.id(), k.name.clone()];
        for (_, span, _) in questions {
            let mine: Vec<&str> = cs[span.clone()].iter().copied().filter(|c| k.courses.contains(c)).collect();
            r.push(mine.join(", "));
        }
        rows.push(r);
    }
    rows
}

#[test]
fn groups_in_form_questions() {
    // A form with a question per 선택군: each answer names the courses picked in it.
    let kids = kids(3, 90, 5);
    let cs = chosen(&kids);
    let questions: [Question; 4] = [
        ("[1군] 다음 중 1과목을 고르세요", 0..4, Some((1, 1))),
        ("2군 (택2)", 4..9, Some((2, 2))),
        ("과학 1~2과목", 9..13, Some((1, 2))),
        ("그 밖에 듣고 싶은 과목", 13..cs.len(), None),
    ];
    let rows = form_rows(&kids, &cs, &questions);
    let mut utf8 = vec![0xEF, 0xBB, 0xBF];
    utf8.extend(csv(&rows).bytes());
    for (kind, bytes) in [("csv", utf8), ("xlsx", xlsx(&rows))] {
        let (_, reg) = read(&bytes);
        assert_eq!((reg.layout, reg.header, reg.course_row, reg.group_row), (Layout::Names, 0, 0, Some(0)), "{kind}");
        same(&reg, &kids, true);
        // the last question reads as no 선택군; a group's courses come most chosen first
        let groups: Vec<Group> = questions[..3]
            .iter()
            .map(|(name, span, pick)| Group {
                name: name.to_string(),
                pick: *pick,
                courses: reg
                    .courses
                    .iter()
                    .filter(|c| cs[span.clone()].contains(&c.name.as_str()))
                    .map(|c| c.name.clone())
                    .collect(),
            })
            .collect();
        assert_eq!(reg.groups, groups, "{kind}");
        assert_eq!(reg.warnings, off_words(&kids, &groups), "{kind}");
    }
    // one question that says how many: a group; one that does not, or questions numbered
    // 선택1, 선택2: none
    for (q, groups) in [("선택 과목 (택5)", 1), ("선택 과목", 0), ("선택1", 0)] {
        let mut rows = forms_rows(&kids);
        rows[0][4] = q.to_string();
        let (_, reg) = read(csv(&rows).as_bytes());
        assert_eq!((reg.layout, reg.groups.len()), (Layout::Names, groups), "{q}");
        assert_eq!(reg.group_row, (groups > 0).then_some(0), "{q}");
        assert!(reg.warnings.is_empty(), "{q}: {:?}", reg.warnings);
    }
    let rows: Vec<Vec<String>> = names_rows(&kids);
    let (_, reg) = read(csv(&rows).as_bytes());
    assert!(reg.groups.is_empty(), "{:?}", rows[0]);
}

/// Block names of a project.
fn block_ids(p: &Project) -> Vec<&str> {
    p.model.blocks.iter().map(|b| b.id.as_str()).collect()
}

/// Names of the blocks a course may go into.
fn course_blocks<'a>(p: &'a Project, course: &str) -> Vec<&'a str> {
    let c = p.model.courses.iter().find(|c| c.id == course).unwrap();
    c.blocks.iter().map(|&b| p.model.blocks[b].id.as_str()).collect()
}

#[test]
fn blocks_by_groups() {
    // The form of groups_in_form_questions: three 선택군 and a question that is none.
    let kids = kids(3, 90, 5);
    let cs = chosen(&kids);
    let questions: [Question; 4] = [
        ("[1군] 다음 중 1과목을 고르세요", 0..4, Some((1, 1))),
        ("2군 (택2)", 4..9, Some((2, 2))),
        ("과학 1~2과목", 9..13, Some((1, 2))),
        ("그 밖에 듣고 싶은 과목", 13..cs.len(), None),
    ];
    let bytes = csv(&form_rows(&kids, &cs, &questions)).into_bytes();
    let (_, reg) = read(&bytes);
    let p = project::draft(&reg, &DraftOptions { rooms: Some(9), ..DraftOptions::default() }).unwrap();
    let (q, got) = group_blocks(&p, &reg.groups).unwrap();
    // as many blocks as each 선택군 picks; for the courses in none, as many as one student
    // chose of them
    let rest = kids.iter().map(|k| k.courses.iter().filter(|c| cs[13..].contains(c)).count()).max().unwrap();
    assert!(rest >= 2, "{rest}");
    let letters: Vec<String> = (0..rest).map(project::block_name).collect();
    let mut want = vec!["1군", "2군-1", "2군-2", "과학-1", "과학-2"];
    want.extend(letters.iter().map(String::as_str));
    assert_eq!(block_ids(&q), want);
    assert!(q.model.blocks.iter().all(|b| b.rooms == Some(9) && b.kind.is_empty()), "the rooms of every old block");
    for (i, (_, span, _)) in questions.iter().enumerate() {
        for c in &cs[span.clone()] {
            let at = course_blocks(&q, c);
            match i {
                0 => assert_eq!(at, ["1군"], "{c}"),
                1 => assert_eq!(at, ["2군-1", "2군-2"], "{c}"),
                2 => assert_eq!(at, ["과학-1", "과학-2"], "{c}"),
                _ => assert_eq!(at, want, "{c}: a course in no 선택군 may go anywhere"),
            }
        }
    }
    let mut parts: Vec<GroupBlocks> = reg
        .groups
        .iter()
        .zip([vec!["1군"], vec!["2군-1", "2군-2"], vec!["과학-1", "과학-2"]])
        .map(|(g, b)| GroupBlocks {
            name: g.name.clone(),
            blocks: b.iter().map(|x| x.to_string()).collect(),
            courses: g.courses.clone(),
        })
        .collect();
    let others: Vec<String> =
        p.model.courses.iter().map(|c| c.id.clone()).filter(|c| cs[13..].contains(&c.as_str())).collect();
    parts.push(GroupBlocks { name: String::new(), blocks: letters.clone(), courses: others });
    assert_eq!(got, parts);
    // the rest of the project stays
    assert_eq!(
        (&q.model.students, &q.model.teachers, &q.model.rules, &q.title),
        (&p.model.students, &p.model.teachers, &p.model.rules, &p.title)
    );
    for (a, b) in q.model.courses.iter().zip(&p.model.courses) {
        assert_eq!(
            (&a.id, a.min, a.max, a.min_sections, a.max_sections),
            (&b.id, b.min, b.max, b.min_sections, b.max_sections)
        );
    }

    // A plan keeps every section in its course's blocks, and the check finds nothing hard.
    let mut now = || 0.0;
    let o = blockplan::solve::SolveOptions { seconds: 600.0, polls: Some(3_000), start: None };
    let s = blockplan::solve::solve(&q.model, &o, &mut now, &mut |_, _| {}).unwrap();
    let plan = s.plan.unwrap();
    assert!(plan.sections.iter().all(|x| q.model.courses[x.course].blocks.contains(&x.block)));
    assert_eq!(s.report.unwrap().hard, 0);

    // The page's way (the op, with the groups as op_import reports them) and the CLI's
    // (op_import with by_groups) make the same project.
    use blockmodel::json::{self, Value};
    let read_json = |t: &str| json::parse(t).unwrap();
    let plain = read_json(&blockplan::ops::import_op(&bytes, r#"{"rooms": 9}"#).unwrap());
    let groups =
        json::to_string(&json::obj([("groups", plain.get("registration").unwrap().get("groups").unwrap().clone())]));
    let page =
        read_json(&blockplan::ops::group_blocks_op(&json::to_string(plain.get("project").unwrap()), &groups).unwrap());
    let cli = read_json(&blockplan::ops::import_op(&bytes, r#"{"rooms": 9, "by_groups": true}"#).unwrap());
    assert_eq!(page.get("project"), cli.get("project"));
    assert_eq!(page.get("project"), Some(&project::to_value(&q)));
    assert_eq!(page.get("groups"), cli.get("group_blocks"));
    assert_eq!(plain.get("group_blocks"), Some(&Value::Null));
    let words = json::to_string(cli.get("group_blocks").unwrap());
    assert!(words.starts_with(r#"[{"name":"[1군] 다음 중 1과목을 고르세요","blocks":["1군"],"courses":["#), "{words}");
    for bad in
        ["{}", r#"{"groups": [{"name": "1군"}]}"#, r#"{"groups": [{"name": "1군", "pick": [2, 1], "courses": []}]}"#]
    {
        let e = blockplan::ops::group_blocks_op(&json::to_string(plain.get("project").unwrap()), bad).unwrap_err();
        assert!(e.contains("선택군(groups)은"), "{bad}: {e}");
    }
}

#[test]
fn group_block_names_and_kinds() {
    // A made-up project: a course per 선택군, each picked by someone.
    let made = |labels: &[&str], picks: &[Option<(u32, u32)>]| {
        let courses: Vec<String> = (0..labels.len()).map(|i| format!("과목{i}")).collect();
        let v = format!(
            r#"{{"blocks": [{{"id": "A", "rooms": 3}}, {{"id": "B", "rooms": 4}}], "courses": [{}], "students": [{{"id": "1", "courses": [{}]}}]}}"#,
            courses.iter().map(|c| format!(r#"{{"id": "{c}"}}"#)).collect::<Vec<_>>().join(", "),
            courses.iter().map(|c| format!(r#""{c}""#)).collect::<Vec<_>>().join(", ")
        );
        let p = project::parse(&v).unwrap();
        let groups: Vec<Group> = labels
            .iter()
            .zip(picks)
            .zip(&courses)
            .map(|((l, pick), c)| Group { name: l.to_string(), pick: *pick, courses: vec![c.clone()] })
            .collect();
        (p, groups)
    };
    let one = Some((1, 1));
    let labels = [
        "1군(택1)",
        "[B군] 다음 중 1과목",
        "과학 (택1~2)",
        "탐구 택 2",
        "선택군 1",
        "가군",
        "수학·정보 (택1)",
        "교양 2과목",
        "(가) 예술 (택1)",
    ];
    let (p, groups) = made(&labels, &[one; 9]);
    let (q, _) = group_blocks(&p, &groups).unwrap();
    assert_eq!(block_ids(&q), ["1군", "B군", "과학", "탐구", "선택군 1", "가군", "수학·정보", "교양", "(가) 예술"]);
    assert!(q.model.blocks.iter().all(|b| b.rooms.is_none()), "the old blocks had different rooms");
    // a label with nothing short left, or two the same: letters for all
    for labels in [["1군", "[사회] 다음 중에서 하나를 고르세요"], ["과학 (택1)", "과학 (택2)"]] {
        let (p, groups) = made(&labels, &[one, one]);
        assert_eq!(block_ids(&group_blocks(&p, &groups).unwrap().0), ["A", "B"], "{labels:?}");
    }
    // a count over the courses of a group: one block per course at most; no count: as many
    // as one student picked
    let (p, mut groups) = made(&["1군", "2군"], &[Some((3, 3)), None]);
    groups[1].courses.push(String::from("과목0"));
    let (q, got) = group_blocks(&p, &groups).unwrap();
    assert_eq!(block_ids(&q), ["1군", "2군-1", "2군-2"]);
    assert_eq!(course_blocks(&q, "과목0"), ["1군", "2군-1", "2군-2"], "in two 선택군: the blocks of both");
    assert_eq!(got[1].courses, ["과목1", "과목0"]);
    // kinds: a 선택군's blocks are of its courses' kind; two kinds in one cannot share a block
    let v = r#"{"blocks": [{"id": "A", "kind": "3학점"}, {"id": "B", "kind": "2학점"}],
        "courses": [{"id": "물리", "kind": "3학점"}, {"id": "화학", "kind": "3학점"}, {"id": "음악", "kind": "2학점"}, {"id": "미술", "kind": "2학점"}],
        "students": [{"id": "1", "courses": ["물리", "음악"]}, {"id": "2", "courses": ["화학", "미술"]}]}"#;
    let p = project::parse(v).unwrap();
    let g = |name: &str, cs: &[&str]| Group {
        name: name.into(),
        pick: one,
        courses: cs.iter().map(|c| c.to_string()).collect(),
    };
    let (q, got) = group_blocks(&p, &[g("1군", &["물리", "화학"])]).unwrap();
    assert_eq!(
        q.model.blocks.iter().map(|b| (b.id.as_str(), b.kind.as_str())).collect::<Vec<_>>(),
        [("1군", "3학점"), ("A", "2학점")]
    );
    assert_eq!(course_blocks(&q, "음악"), ["A"]);
    assert_eq!(
        got[1],
        GroupBlocks {
            name: String::new(),
            blocks: vec![String::from("A")],
            courses: vec![String::from("음악"), String::from("미술")]
        }
    );
    let e = group_blocks(&p, &[g("1군", &["물리", "음악"])]).unwrap_err();
    assert_eq!(e, "선택군 '1군'에 블록 종류가 다른 과목이 있어 한 블록에 둘 수 없어요: 물리 (3학점), 음악 (2학점)");
    let e = group_blocks(&p, &[]).unwrap_err();
    assert!(e.starts_with("선택군이 없어요"), "{e}");
}
