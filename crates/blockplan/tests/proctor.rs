//! From the exam timetable to the exam rooms: the envelopes of papers for each room, and the
//! proctoring rota. The workbook `exam-proctor` writes is read by the proctor app's own
//! reader (crates/proctor) as its timetable and rooms, a teacher list is added, and the
//! proctor solver assigns every room of every exam period. Checked against blockplan's
//! timetable, not proctor's reading of it: no teacher watches a room while an exam of their
//! own subject is sat, electives sharing a period included.

mod common;

use std::time::Instant;

use blockplan::exam::{ExamDraft, ExamModel, ExamOptions, Slot, Timetable, draft, solve, weekdays_from};
use blockplan::export::{PROCTOR_SHEETS, proctor_xlsx};
use blockplan::solve::SolveOptions;
use common::*;
use proctor::json::{self as pj, Json};

/// The made-up school of 240 second-year students in 8 classes after its block plan, with
/// 문학 and 영어Ⅰ sat by everyone, and its exam timetable. Each course runs in one block
/// (선택군), so the courses of a block share no student and their exams share a period.
fn school() -> (ExamModel, Timetable) {
    let mut p = project_for(&kids(31, 240, 5), 6, 10);
    for (c, course) in p.model.courses.iter_mut().enumerate() {
        course.blocks = vec![c % 6];
    }
    let t0 = Instant::now();
    let mut now = || t0.elapsed().as_secs_f64() * 1000.0;
    let planned = blockplan::solve::solve(
        &p.model,
        &SolveOptions { seconds: 600.0, polls: Some(6_000), start: None },
        &mut now,
        &mut |_, _| {},
    )
    .unwrap();
    let plan = planned.plan.unwrap();
    let o = ExamDraft {
        common: vec![String::from("문학"), String::from("영어Ⅰ")],
        title: Some(String::from("2027학년도 1학기 기말고사")),
        ..ExamDraft::default()
    };
    let m = draft(&p, Some(&plan), &o).unwrap();
    let s = solve(&m, &ExamOptions { seconds: 600.0, polls: Some(20_000), start: None }, &mut now, &mut |_, _| {});
    (m, s.timetable.unwrap())
}

fn read(bytes: &[u8]) -> Json {
    let r = proctor::read::read(bytes, None).unwrap();
    pj::parse(&proctor::read::to_json(&r)).unwrap()
}

fn arr<'a>(j: &'a Json, k: &str) -> &'a [Json] {
    j.get(k).and_then(Json::as_arr).unwrap()
}

/// A teacher for every exam (subject = the course) and general ones, eight of them homeroom
/// teachers of 2-1..2-8.
fn teachers(m: &ExamModel) -> String {
    let mut rows: Vec<String> = Vec::new();
    for (i, e) in m.exams.iter().enumerate() {
        rows.push(format!("{{\"name\":\"T{i}\",\"subjects\":[{}],\"homeroom\":\"\"}}", pj_str(&e.id)));
    }
    for (i, subject) in ["수학", "수학", "체육", "체육", "음악", "국어", "영어", "과학", "사회", "정보", "보건", "진로"]
        .iter()
        .enumerate()
    {
        let homeroom = if i < 8 { format!("2-{}", i + 1) } else { String::new() };
        rows.push(format!("{{\"name\":\"G{i}\",\"subjects\":[{}],\"homeroom\":\"{homeroom}\"}}", pj_str(subject)));
    }
    format!("[{}]", rows.join(","))
}

fn pj_str(s: &str) -> String {
    let mut o = String::new();
    pj::write(&mut o, &Json::Str(s.to_string()));
    o
}

#[test]
fn exam_timetable_to_proctoring_rota() {
    let (m, t) = school();
    let dates = weekdays_from("2027-07-06", m.days.len()).unwrap();
    let book = proctor_xlsx(&m, &t, Some(&dates)).unwrap();
    assert_eq!(book.grades, [2]);
    assert_eq!(book.rooms, (1..=8).map(|c| format!("2-{c}")).collect::<Vec<_>>());
    assert!(book.notes.is_empty(), "{:?}", book.notes);
    let sheets = blockplan::table::xlsx_sheets(&book.bytes).unwrap();
    assert_eq!(sheets.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), PROCTOR_SHEETS);

    // proctor reads the timetable and the rooms, and an empty teacher list
    let found = read(&book.bytes);
    let kinds: Vec<(&str, usize)> = arr(&found, "found")
        .iter()
        .map(|f| (f.get("kind").and_then(Json::as_str).unwrap(), f.get("rows").and_then(Json::as_usize).unwrap()))
        .collect();
    let placed: usize = t.at.iter().flatten().count();
    assert_eq!(placed, m.exams.len());
    assert_eq!(kinds, [("timetable", placed), ("teachers", 0), ("rooms", 8)], "a row per exam, read back");
    assert!(arr(&found, "warnings").is_empty(), "{:?}", arr(&found, "warnings"));

    let (mut exams, mut rooms) = (String::new(), String::new());
    pj::write(&mut exams, found.get("exams").unwrap());
    pj::write(&mut rooms, found.get("rooms").unwrap());
    let text = format!(
        "{{\"title\":\"기말고사\",\"exams\":{exams},\"rooms\":{rooms},\"halls\":[],\"teachers\":{},\"rules\":{{\"own_subject\":\"slot\",\"homeroom\":true,\"max_per_day\":2,\"max_consecutive\":2}},\"seed\":7}}",
        teachers(&m)
    );
    let p = proctor::problem::from_json(&pj::parse(&text).unwrap()).unwrap();
    assert!(p.warnings.is_empty(), "{:?}", p.warnings);

    // proctor's days are blockplan's: the dates of the school days, named alike
    let names: Vec<&str> = p.days.iter().map(|d| d.label.as_str()).collect();
    assert_eq!(names.len(), m.days.len());
    assert_eq!(names[0], "7/6(화)");
    // each blockplan period with an exam is one proctor slot, holding the same exams
    let slot_of =
        |s: Slot| p.slots.iter().position(|x| p.days[x.day].label == names[s.day] && x.period == s.period).unwrap();
    let mut electives = 0;
    for s in m.slots() {
        let mut here: Vec<&str> =
            (0..m.exams.len()).filter(|&e| t.at[e] == Some(s)).map(|e| m.exams[e].id.as_str()).collect();
        if here.is_empty() {
            continue;
        }
        here.sort_unstable();
        let x = &p.slots[slot_of(s)];
        let mut theirs: Vec<&str> = x.exams.iter().map(|e| e.1.as_str()).collect();
        theirs.sort_unstable();
        assert_eq!(theirs, here, "{}", m.slot_name(s));
        assert!(x.exams.iter().all(|e| e.0 == 2));
        if here.len() > 1 {
            electives += 1;
        }
    }
    assert!(electives >= 3, "only {electives} periods hold several electives");

    // the rota: every room of every exam period watched, by the checker
    let o = proctor::run("solve", text.as_bytes(), b"");
    let j = pj::parse(&o.meta).unwrap();
    assert_eq!(j.get("status").and_then(Json::as_str), Some("assigned"), "{}", &o.meta[..o.meta.len().min(600)]);
    let duties = proctor::duties_from(j.get("duties").unwrap(), &p).unwrap();
    let r = proctor::check::check(&p, &duties);
    assert!(r.ok(), "{:?}", r.violations.iter().map(|v| &v.text).collect::<Vec<_>>());
    assert_eq!(duties.len(), p.slots.len() * 8, "one 정감독 for each of 8 rooms in each period");
    // and, from blockplan's timetable: no teacher watches while their own exam is sat
    for (e, exam) in m.exams.iter().enumerate() {
        let s = slot_of(t.at[e].unwrap());
        let own = p.teachers.iter().position(|x| x.name == format!("T{e}")).unwrap();
        assert!(
            duties.iter().all(|d| !(d.slot == s && d.teacher == own)),
            "the teacher of {} watches a room while it is sat",
            exam.id
        );
    }
    println!(
        "proctor: {} exams in {} periods ({electives} with electives side by side) → proctor's timetable and 8 rooms, {} duties assigned and checked, no teacher on duty during their own exam",
        m.exams.len(),
        p.slots.len(),
        duties.len()
    );
}

#[test]
fn days_without_dates_and_ids_without_classes() {
    let (m, t) = school();
    // without a first day, the days' names fill the date column and proctor keeps them
    let book = proctor_xlsx(&m, &t, None).unwrap();
    let found = read(&book.bytes);
    let days: Vec<&str> = arr(&found, "exams").iter().map(|e| e.get("day").and_then(Json::as_str).unwrap()).collect();
    assert!(days.iter().all(|d| m.days.iter().any(|x| x.name == *d)), "{days:?}");
    let help = &blockplan::table::xlsx_sheets(&book.bytes).unwrap()[3].1;
    assert!(help.iter().any(|r| r[0].contains("실제 날짜")), "the help asks for real dates");
    // dates must be one per day
    assert!(proctor_xlsx(&m, &t, Some(&[String::from("2027-07-06")])).is_err());
    // an exam without a period is left out, and said so
    let mut short = t.clone();
    short.at[0] = None;
    let b = proctor_xlsx(&m, &short, None).unwrap();
    assert!(b.notes.iter().any(|n| n.contains(&m.exams[0].id)), "{:?}", b.notes);
    // students named only by name: no grade or class to make rooms of
    let mut named = m.clone();
    for (i, s) in named.students.iter_mut().enumerate() {
        s.id = format!("학생{i}");
    }
    let e = proctor_xlsx(&named, &t, None).unwrap_err();
    assert!(e.contains("학번"), "{e}");
    // a few such students among the rest are counted, not placed
    let mut some = m.clone();
    some.students[0].id = String::from("전학생");
    let b = proctor_xlsx(&some, &t, None).unwrap();
    assert_eq!(b.rooms.len(), 8);
    assert!(b.notes.iter().any(|n| n.contains("1명")), "{:?}", b.notes);
}

/// The 시험지 봉투 sheet: an envelope for each exam and room, holding a paper for each of
/// the room's students sitting it then; together every taker's paper, once.
#[test]
fn envelopes_hold_every_paper() {
    let (m, t) = school();
    let bytes = blockplan::export::exam_xlsx(&m, &t, None, &[]);
    let sheets = blockplan::table::xlsx_sheets(&bytes).unwrap();
    let (name, rows) = &sheets[4];
    assert_eq!(name, "시험지 봉투");
    assert_eq!(rows[0], ["날짜", "교시", "과목", "고사실", "부수"]);
    let takers = m.takers();
    let mut seen = std::collections::BTreeSet::new();
    for (e, exam) in m.exams.iter().enumerate() {
        let s = t.at[e].unwrap();
        let mine: Vec<&Vec<String>> = rows[1..].iter().filter(|r| r[2] == exam.id).collect();
        let total: usize = mine.iter().map(|r| r[4].parse::<usize>().unwrap()).sum();
        assert_eq!(total, takers[e].len(), "{}", exam.id);
        for r in mine {
            assert_eq!((r[0].as_str(), r[1].as_str()), (m.days[s.day].name.as_str(), s.period.to_string().as_str()));
            let room = &r[3];
            let here = takers[e].iter().filter(|&&x| blockplan::export::homeroom(&m.students[x].id) == *room).count();
            assert_eq!(r[4], here.to_string(), "{} {room}", exam.id);
            assert!(seen.insert((exam.id.clone(), room.clone())), "one envelope per exam and room");
        }
    }
    println!("exam: {} envelopes for {} exams, every taker's paper once", rows.len() - 1, m.exams.len());
}
