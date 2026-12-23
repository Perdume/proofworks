//! Fixtures for every rule: the checker finds exactly the expected violations with the
//! expected Korean messages, and the encoding pinned to the same plan agrees (satisfiable
//! at the checker's cost when the plan is valid, unsatisfiable when it is not and the fault
//! is one the encoding can see). Also the bound's reasons, word for word.

mod common;

use blockmodel::{Model, Plan, Section, ViolationKind as K, bound, check, encode};
use common::*;
use satkit::maxsat::Outcome;

const BASE: &str = r#"
  "blocks": [{"id": "A", "rooms": 2}, "B", "C"],
  "teachers": [
    {"id": "김민수", "courses": ["물리학", "화학"], "max": 2},
    {"id": "박지영", "courses": ["물리학"]}
  ],
  "students": [
    {"id": "1", "courses": ["물리학", "화학"]},
    {"id": "2", "courses": ["물리학", "경제"]},
    {"id": "3", "courses": ["물리학", "경제"]},
    {"id": "4", "courses": ["화학", "지리"]}
  ]"#;

/// The base school with course list `courses` and extra top-level fields.
fn model(courses: &str, extra: &str) -> Model {
    let text = format!(r#"{{"courses": [{courses}], {extra} {BASE}}}"#);
    Model::from_json(&text).unwrap_or_else(|e| panic!("{e}\n{text}"))
}

const COURSES: &str =
    r#"{"id": "물리학", "max": 2}, {"id": "화학", "min": 2}, {"id": "경제", "blocks": ["A", "B"]}, "지리""#;
const APART: &str = r#""rules": [{"type": "apart", "courses": ["경제", "지리"]}],"#;

fn base() -> Model {
    model(COURSES, APART)
}

/// The valid plan the other fixtures start from.
const GOOD: &[&str] = &["물리학 A 김민수: 1 2", "물리학 A 박지영: 3", "경제 B: 2 3", "화학 B 김민수: 1 4", "지리 C: 4"];

/// Rows "course block [teacher]: students".
fn plan(m: &Model, rows: &[&str], dropped: &[(&str, &str)]) -> Plan {
    let mut sections = Vec::new();
    for row in rows {
        let (head, who) = row.split_once(':').unwrap();
        let h: Vec<&str> = head.split_whitespace().collect();
        sections.push(Section {
            course: m.course_index(h[0]).unwrap(),
            block: m.block_index(h[1]).unwrap(),
            teacher: h.get(2).map(|t| m.teacher_index(t).unwrap()),
            students: who.split_whitespace().map(|s| m.student_index(s).unwrap()).collect(),
        });
    }
    let dropped = dropped.iter().map(|(s, c)| (m.student_index(s).unwrap(), m.course_index(c).unwrap())).collect();
    Plan { sections, dropped }
}

/// Whether the encoding can see the fault (see `pins_of`).
#[derive(PartialEq)]
enum Seen {
    Yes,
    No,
}

fn case(m: &Model, rows: &[&str], dropped: &[(&str, &str)], want: &[K], seen: Seen) -> Vec<String> {
    let p = plan(m, rows, dropped);
    let rep = check(m, &p).unwrap();
    let got: Vec<K> = rep.violations.iter().map(|v| v.kind).collect();
    let msgs: Vec<String> = rep.violations.iter().map(|v| v.message.clone()).collect();
    assert_eq!(got, want, "rows {rows:?}\nmessages {msgs:?}");
    assert_eq!(rep.hard, rep.violations.iter().filter(|v| v.hard).count());
    let (w, dec) = encode(m).unwrap();
    let res = solve(&w, &pins_of(m, &dec, &p), None);
    if rep.feasible() {
        assert_eq!(res.outcome, Outcome::Optimum, "rows {rows:?}");
        assert_eq!(res.cost, Some(rep.cost), "rows {rows:?}");
    } else if seen == Seen::Yes {
        assert_eq!(res.outcome, Outcome::HardUnsat, "rows {rows:?}\nmessages {msgs:?}");
    } else {
        assert_eq!(res.outcome, Outcome::Optimum, "the encoding cannot see this fault, rows {rows:?}");
    }
    msgs
}

fn with(rows: &[&str], from: &str, to: &str) -> Vec<String> {
    let mut out: Vec<String> = rows.iter().map(|r| r.to_string()).collect();
    match out.iter().position(|r| r == from) {
        Some(i) if to.is_empty() => {
            out.remove(i);
        }
        Some(i) => out[i] = to.to_string(),
        None => panic!("no row {from}"),
    }
    out
}

fn refs(v: &[String]) -> Vec<&str> {
    v.iter().map(String::as_str).collect()
}

#[test]
fn valid_plan_and_drops() {
    let m = base();
    let msgs = case(&m, GOOD, &[], &[], Seen::Yes);
    assert!(msgs.is_empty());
    let rows = with(GOOD, "지리 C: 4", "");
    let msgs = case(&m, &refs(&rows), &[("4", "지리")], &[K::Dropped], Seen::Yes);
    assert_eq!(msgs, ["4: 지리를 넣지 못함 (선택 조정 필요)"]);
    assert_eq!(check(&m, &plan(&m, &refs(&rows), &[("4", "지리")])).unwrap().cost, 1);
    // Without drops the same plan has no answer.
    let strict = model(COURSES, &format!("{APART} \"allow_drop\": false,"));
    let msgs = case(&strict, &refs(&rows), &[("4", "지리")], &[K::DropNotAllowed], Seen::Yes);
    assert_eq!(msgs, ["4: 지리를 넣지 못함 (모든 선택을 넣어야 하는 설정)"]);
    let msgs = case(&m, &refs(&rows), &[], &[K::Missing], Seen::Yes);
    assert_eq!(msgs, ["4: 지리가 어느 반에도 없음"]);
    let msgs = case(&m, GOOD, &[("4", "지리")], &[K::Twice, K::Dropped], Seen::Yes);
    assert_eq!(msgs[0], "4: 지리가 2번 들어감 (반 1, 빠진 선택 1)");
}

#[test]
fn students() {
    let m = base();
    // 화학 to C and 지리 to B: no clash, but 경제 and 지리 meet in B.
    let rows = with(&refs(&with(GOOD, "화학 B 김민수: 1 4", "화학 C 김민수: 1 4")), "지리 C: 4", "지리 B: 4");
    let msgs = case(&m, &refs(&rows), &[], &[K::Apart], Seen::Yes);
    assert_eq!(msgs, ["경제, 지리: 같은 블록(B)에 열면 안 되는 과목"]);
    // 지리 to B: student 4 has 화학 and 지리 in B.
    let rows = with(GOOD, "지리 C: 4", "지리 B: 4");
    let msgs = case(&m, &refs(&rows), &[], &[K::StudentClash, K::Apart], Seen::Yes);
    assert_eq!(msgs[0], "4: B 블록에 화학, 지리가 겹침");
    // A student in a course they did not choose, and a drop of a course they did not choose.
    let rows = with(GOOD, "물리학 A 박지영: 3", "물리학 A 박지영: 3 4");
    let msgs = case(&m, &refs(&rows), &[], &[K::NotChosen], Seen::No);
    assert_eq!(msgs, ["4: 고르지 않은 물리학 반(A 블록)에 들어 있음"]);
    let msgs = case(&m, GOOD, &[("1", "지리")], &[K::NotChosen], Seen::No);
    assert_eq!(msgs, ["1: 고르지 않은 지리가 빠진 선택 목록에 있음"]);
}

#[test]
fn sections() {
    let m = base();
    let rows = with(&refs(&with(GOOD, "물리학 A 김민수: 1 2", "물리학 A 김민수: 1 2 3")), "물리학 A 박지영: 3", "");
    let msgs = case(&m, &refs(&rows), &[], &[K::TooLarge], Seen::Yes);
    assert_eq!(msgs, ["물리학 A 블록 1반: 3명, 최대 2명보다 많음"]);
    let rows = with(GOOD, "화학 B 김민수: 1 4", "화학 B 김민수: 4");
    let msgs = case(&m, &refs(&rows), &[("1", "화학")], &[K::TooSmall, K::Dropped], Seen::Yes);
    assert_eq!(msgs, ["화학 B 블록 1반: 1명, 최소 2명보다 적음", "1: 화학을 넣지 못함 (선택 조정 필요)"]);
    let rows = with(GOOD, "지리 C: 4", "지리 C:");
    let msgs = case(&m, &refs(&rows), &[("4", "지리")], &[K::EmptySection, K::Dropped], Seen::Yes);
    assert_eq!(msgs[0], "지리 C 블록 1반: 학생이 없는 반");
    let rows = with(GOOD, "경제 B: 2 3", "경제 C: 2 3");
    let msgs = case(&m, &refs(&rows), &[], &[K::WrongBlock, K::Apart], Seen::Yes);
    assert_eq!(msgs[0], "경제 C 블록 1반: 이 과목을 열 수 없는 블록 (열 수 있는 블록: A, B)");
    let rows = with(GOOD, "지리 C: 4", "지리 A: 4");
    let msgs = case(&m, &refs(&rows), &[], &[K::Rooms], Seen::Yes);
    assert_eq!(msgs, ["A 블록: 3개 반, 교실 2개보다 많음"]);
    // Section counts: at most one 물리학 section in a block, at most one in all, at least two 지리.
    let one = model(
        r#"{"id": "물리학", "max": 2, "per_block": 1}, {"id": "화학", "min": 2}, {"id": "경제", "blocks": ["A", "B"]}, "지리""#,
        APART,
    );
    let msgs = case(&one, GOOD, &[], &[K::PerBlock], Seen::Yes);
    assert_eq!(msgs, ["물리학: A 블록에 2개 반, 한 블록에 최대 1개 반"]);
    let single = model(
        r#"{"id": "물리학", "max": 2, "sections": 1}, {"id": "화학", "min": 2}, {"id": "경제", "blocks": ["A", "B"]}, "지리""#,
        APART,
    );
    let msgs = case(&single, GOOD, &[], &[K::PerBlock, K::SectionCount], Seen::Yes);
    assert_eq!(msgs[1], "물리학: 모두 2개 반, 최대 1개 반");
    let two = model(
        r#"{"id": "물리학", "max": 2}, {"id": "화학", "min": 2}, {"id": "경제", "blocks": ["A", "B"]}, {"id": "지리", "sections": {"min": 2}}"#,
        APART,
    );
    let msgs = case(&two, GOOD, &[], &[K::SectionCount], Seen::Yes);
    assert_eq!(msgs, ["지리: 모두 1개 반, 최소 2개 반"]);
}

#[test]
fn special_rooms() {
    // 물리학 and 화학 share one 과학실: the good plan has two 물리학 sections in A.
    let lab = r#""rules": [{"type": "apart", "courses": ["경제", "지리"]},
                          {"type": "rooms", "name": "과학실", "rooms": 1, "courses": ["물리학", "화학"]}],"#;
    let m = model(COURSES, lab);
    let msgs = case(&m, GOOD, &[], &[K::SpecialRooms], Seen::Yes);
    assert_eq!(msgs, ["A 블록: 과학실을 쓰는 반 2개, 과학실 1개보다 많음"]);
    // the second 물리학 section in C: one lab section a block
    let rows = with(GOOD, "물리학 A 박지영: 3", "물리학 C 박지영: 3");
    assert!(case(&m, &refs(&rows), &[], &[], Seen::Yes).is_empty());
    // two rooms: as it was
    let two = model(COURSES, &lab.replace("\"rooms\": 1", "\"rooms\": 2"));
    assert!(case(&two, GOOD, &[], &[], Seen::Yes).is_empty());
    // without a name the rooms are 특별실; the JSON keeps the rule
    let unnamed = model(COURSES, r#""rules": [{"type": "rooms", "rooms": 1, "courses": ["물리학"]}],"#);
    let msgs = case(&unnamed, GOOD, &[], &[K::SpecialRooms], Seen::Yes);
    assert_eq!(msgs, ["A 블록: 특별실을 쓰는 반 2개, 특별실 1개보다 많음"]);
    for x in [&m, &two, &unnamed] {
        assert_eq!(&Model::from_json(&x.to_json()).unwrap(), x);
    }
    // the JSON's mistakes, said where they are
    let bad = |rule: &str| {
        let text = format!(r#"{{"courses": [{COURSES}], "rules": [{rule}], {BASE}}}"#);
        Model::from_json(&text).unwrap_err().to_string()
    };
    assert!(bad(r#"{"type": "rooms", "courses": ["물리학"]}"#).contains("rules[0].rooms"));
    assert!(bad(r#"{"type": "rooms", "rooms": 0, "courses": ["물리학"]}"#).contains("1 이상"));
    assert!(bad(r#"{"type": "rooms", "rooms": 1, "courses": []}"#).contains("하나 이상"));
    assert!(bad(r#"{"type": "rooms", "rooms": 1, "courses": ["천문학"]}"#).contains("없는 과목 '천문학'"));
    assert!(bad(r#"{"type": "lab", "rooms": 1, "courses": ["물리학"]}"#).contains("apart, rooms만"));
}

#[test]
fn teachers() {
    let m = base();
    let rows = with(GOOD, "물리학 A 박지영: 3", "물리학 A: 3");
    let msgs = case(&m, &refs(&rows), &[], &[K::NoTeacher], Seen::Yes);
    assert_eq!(msgs, ["물리학 A 블록 2반: 교사가 없음"]);
    let rows = with(GOOD, "화학 B 김민수: 1 4", "화학 B 박지영: 1 4");
    let msgs = case(&m, &refs(&rows), &[], &[K::NotQualified], Seen::Yes);
    assert_eq!(msgs, ["화학 B 블록 1반: 박지영은 이 과목을 가르치는 교사로 등록되지 않음"]);
    let rows = with(GOOD, "물리학 A 박지영: 3", "물리학 A 김민수: 3");
    let msgs = case(&m, &refs(&rows), &[], &[K::TeacherClash, K::TeacherLoad], Seen::Yes);
    assert_eq!(msgs, ["김민수: A 블록에 2개 반 (물리학, 물리학)", "김민수: 모두 3개 반, 최대 2개 반"]);
    let rows = with(GOOD, "물리학 A 박지영: 3", "물리학 C 김민수: 3");
    let msgs = case(&m, &refs(&rows), &[], &[K::TeacherLoad], Seen::Yes);
    assert_eq!(msgs, ["김민수: 모두 3개 반, 최대 2개 반"]);
    // 박지영 comes only on the days of blocks B and C (a part-time teacher).
    let mut m = base();
    m.teachers[1].blocks = vec![1, 2];
    let msgs = case(&m, GOOD, &[], &[K::TeacherAway], Seen::Yes);
    assert_eq!(msgs, ["물리학 A 블록 2반: 박지영은 A 블록에 올 수 없음 (올 수 있는 블록: B, C)"]);
    let rows = with(GOOD, "물리학 A 박지영: 3", "물리학 C 박지영: 3");
    assert!(case(&m, &refs(&rows), &[], &[], Seen::Yes).is_empty());
    // the file names the blocks, and writes them back only when they are not all
    let text = m.to_json();
    assert!(text.contains(r#"{"id":"김민수","courses":["물리학","화학"],"max":2}"#), "{text}");
    assert!(text.contains(r#"{"id":"박지영","courses":["물리학"],"blocks":["B","C"]}"#), "{text}");
    assert_eq!(Model::from_json(&text).unwrap(), m);
    let bad = |t: &str| {
        Model::from_json(&format!(
            r#"{{"blocks": ["A", "B"], "courses": ["물리학"], "students": [], "teachers": [{t}]}}"#
        ))
        .unwrap_err()
        .to_string()
    };
    assert!(bad(r#"{"id": "김", "courses": ["물리학"], "blocks": []}"#).contains("하나는 있어야"));
    assert!(bad(r#"{"id": "김", "courses": ["물리학"], "blocks": ["Z"]}"#).contains("없는 블록 'Z'"));
    assert!(bad(r#"{"id": "김", "courses": ["물리학"], "blocks": ["A", "A"]}"#).contains("두 번"));
}

#[test]
fn bad_indices_are_violations() {
    let m = base();
    let mut p = plan(&m, GOOD, &[]);
    p.sections.push(Section { course: 99, block: 0, teacher: None, students: vec![0] });
    p.sections.push(Section { course: 0, block: 0, teacher: Some(7), students: vec![] });
    p.sections.push(Section { course: 0, block: 0, teacher: None, students: vec![42] });
    p.dropped.push((9, 0));
    p.dropped.push((0, 9));
    let rep = check(&m, &p).unwrap();
    let msgs: Vec<&str> = rep.violations.iter().map(|v| v.message.as_str()).collect();
    assert_eq!(
        msgs,
        [
            "6번째 반: 없는 과목·블록·교사·학생 번호",
            "7번째 반: 없는 과목·블록·교사·학생 번호",
            "8번째 반: 없는 과목·블록·교사·학생 번호",
            "빠진 선택 목록: 없는 학생·과목 번호",
            "빠진 선택 목록: 없는 학생·과목 번호",
        ]
    );
}

#[test]
fn bound_reasons() {
    // A student whose three courses share two blocks.
    let m = Model::from_json(
        r#"{"blocks": ["A", "B"], "courses": ["물리학", "화학", "생명과학"],
            "students": [{"id": "홍길동", "courses": ["물리학", "화학", "생명과학"]}]}"#,
    )
    .unwrap();
    let b = bound(&m).unwrap();
    assert_eq!(b.drops, 1);
    assert_eq!(b.messages(&m), ["홍길동: 고른 과목 3개 중 서로 다른 블록에 넣을 수 있는 것은 2개뿐 (1개는 조정 필요)"]);
    // A course with more takers than seats.
    let m = Model::from_json(
        r#"{"blocks": ["A", "B"], "courses": [{"id": "물리학", "max": 2, "sections": 1}],
            "students": [{"id": "1", "courses": ["물리학"]}, {"id": "2", "courses": ["물리학"]},
                         {"id": "3", "courses": ["물리학"]}]}"#,
    )
    .unwrap();
    let b = bound(&m).unwrap();
    assert_eq!(b.drops, 1);
    assert_eq!(b.messages(&m), ["물리학: 3명이 골랐지만 열 수 있는 반의 자리는 2명뿐 (1명은 조정 필요)"]);
    // Too few takers to open a section, and no section allowed at all.
    let m = Model::from_json(
        r#"{"blocks": ["A"], "courses": [{"id": "물리학", "min": 5}, {"id": "화학", "sections": 0}],
            "students": [{"id": "1", "courses": ["물리학"]}, {"id": "2", "courses": ["물리학", "화학"]}]}"#,
    )
    .unwrap();
    let b = bound(&m).unwrap();
    assert_eq!(b.drops, 3);
    assert_eq!(
        b.messages(&m),
        [
            "물리학: 2명만 골라 반의 최소 인원 5명이 안 되므로 반을 열 수 없음 (2명은 조정 필요)",
            "화학: 1명이 골랐지만 열 수 있는 반이 없음 (1명은 조정 필요)"
        ]
    );
    // Two blocks of one room each, and four sections' worth of takers: the two sections
    // given up leave out one student each at best.
    let m = Model::from_json(
        r#"{"blocks": [{"id": "A", "rooms": 1}, {"id": "B", "rooms": 1}],
            "courses": [{"id": "물리학", "max": 2}, {"id": "화학", "max": 2}, {"id": "경제", "max": 2}],
            "students": [{"id": "1", "courses": ["물리학"]}, {"id": "2", "courses": ["물리학"]},
                         {"id": "3", "courses": ["물리학"]}, {"id": "4", "courses": ["화학"]},
                         {"id": "5", "courses": ["경제"]}]}"#,
    )
    .unwrap();
    let b = bound(&m).unwrap();
    assert_eq!(b.drops, 2);
    assert_eq!(
        b.messages(&m),
        ["블록 A, B의 교실이 모두 2개라 반은 2개까지인데, 신청 인원대로 열려면 반이 4개 필요해요. \
             반 2개를 줄이면 가장 적게 빠지는 경우에도 2명이 빠져요 (물리학 반 2→1개 1명, 화학 반 1→0개 1명)"]
    );
    // Courses kept to some blocks (a 선택군's) share those blocks' rooms: two courses kept
    // to A, one room there, though the three blocks have a room for each course.
    let m = Model::from_json(
        r#"{"blocks": [{"id": "A", "rooms": 1}, {"id": "B", "rooms": 1}, {"id": "C", "rooms": 1}],
            "courses": [{"id": "물리학", "blocks": ["A"]}, {"id": "화학", "blocks": ["A"]}, "경제"],
            "students": [{"id": "1", "courses": ["물리학"]}, {"id": "2", "courses": ["화학"]},
                         {"id": "3", "courses": ["경제"]}]}"#,
    )
    .unwrap();
    let b = bound(&m).unwrap();
    assert_eq!(b.drops, 1);
    assert_eq!(
        b.messages(&m),
        ["물리학, 화학은 블록 A에만 둘 수 있는데 교실이 모두 1개라 반은 1개까지예요. \
             신청 인원대로 열려면 반이 2개 필요해요. 반 1개를 줄이면 가장 적게 빠지는 경우에도 1명이 빠져요 (물리학 반 1→0개 1명)"]
    );
    let (w, _) = encode(&m).unwrap();
    assert_eq!(solve(&w, &[], None).cost, Some(1));
    // Rooms also cap a single course: one room in its only block.
    let m = Model::from_json(
        r#"{"blocks": [{"id": "A", "rooms": 1}, "B"], "courses": [{"id": "물리학", "max": 2, "blocks": ["A"]}],
            "students": [{"id": "1", "courses": ["물리학"]}, {"id": "2", "courses": ["물리학"]},
                         {"id": "3", "courses": ["물리학"]}]}"#,
    )
    .unwrap();
    let b = bound(&m).unwrap();
    assert_eq!(b.drops, 1);
    assert_eq!(b.messages(&m), ["물리학: 3명이 골랐지만 열 수 있는 반의 자리는 2명뿐 (1명은 조정 필요)"]);
    // Two courses share one 과학실 in two blocks: three sections' worth of takers, two lab
    // sections at most; giving up one leaves out one student.
    let m = Model::from_json(
        r#"{"blocks": ["A", "B"],
            "courses": [{"id": "물리학", "max": 2}, {"id": "화학", "max": 2}, {"id": "경제", "max": 2}],
            "rules": [{"type": "rooms", "name": "과학실", "rooms": 1, "courses": ["물리학", "화학"]}],
            "students": [{"id": "1", "courses": ["물리학"]}, {"id": "2", "courses": ["물리학"]},
                         {"id": "3", "courses": ["물리학"]}, {"id": "4", "courses": ["화학"]},
                         {"id": "5", "courses": ["경제"]}]}"#,
    )
    .unwrap();
    let b = bound(&m).unwrap();
    assert_eq!(b.drops, 1);
    assert_eq!(
        b.messages(&m),
        [
            "과학실 1개를 함께 쓰는 물리학, 화학은 블록 A, B에서 반을 2개까지 열 수 있는데, 신청 인원대로 열려면 반이 3개 필요해요. \
             반 1개를 줄이면 가장 적게 빠지는 경우에도 1명이 빠져요 (물리학 반 2→1개 1명)"
        ]
    );
    let (w, _) = encode(&m).unwrap();
    assert_eq!(solve(&w, &[], None).cost, Some(1));
    // One course in the only 컴퓨터실: one section a block, so two in all for five takers.
    let m = Model::from_json(
        r#"{"blocks": ["A", "B"], "courses": [{"id": "프로그래밍", "max": 2}],
            "rules": [{"type": "rooms", "name": "컴퓨터실", "rooms": 1, "courses": ["프로그래밍"]}],
            "students": [{"id": "1", "courses": ["프로그래밍"]}, {"id": "2", "courses": ["프로그래밍"]},
                         {"id": "3", "courses": ["프로그래밍"]}, {"id": "4", "courses": ["프로그래밍"]},
                         {"id": "5", "courses": ["프로그래밍"]}]}"#,
    )
    .unwrap();
    let b = bound(&m).unwrap();
    assert_eq!(b.drops, 1);
    assert_eq!(
        b.messages(&m),
        [
            "프로그래밍: 5명이 골랐지만 컴퓨터실이 1개라 반은 블록마다 1개까지, 열 수 있는 반의 자리는 4명뿐 (1명은 조정 필요)"
        ]
    );
    let (w, _) = encode(&m).unwrap();
    assert_eq!(solve(&w, &[], None).cost, Some(1));
    // Three single-section courses chosen together pairwise, two blocks.
    let m = Model::from_json(
        r#"{"blocks": ["A", "B"], "courses": ["물리학", "화학", "경제"],
            "students": [{"id": "1", "courses": ["물리학", "화학"]}, {"id": "2", "courses": ["화학", "경제"]},
                         {"id": "3", "courses": ["물리학", "경제"]}]}"#,
    )
    .unwrap();
    let b = bound(&m).unwrap();
    assert_eq!(b.drops, 1);
    assert_eq!(
        b.messages(&m),
        [
            "과목 3개(물리학, 화학, 경제)는 반이 하나씩인데 둘씩 모두 함께 고른 학생이 있어 서로 다른 블록이 3개 필요하지만, \
             쓸 수 있는 블록은 2개(A, B)뿐 (함께 고른 학생: 물리학·화학=1, 물리학·경제=3, 화학·경제=2)"
        ]
    );
    let (w, _) = encode(&m).unwrap();
    assert_eq!(solve(&w, &[], None).cost, Some(1));
}

#[test]
fn bound_with_part_time_teachers() {
    // Both of 물리학's teachers and 화학's come only in block B: a student of both loses one;
    // 물리학 has one section a block, so one section in all for its three takers; nobody who
    // teaches 경제 (A or B) comes then.
    let m = Model::from_json(
        r#"{"blocks": ["A", "B", "C"],
            "courses": [{"id": "물리학", "max": 2, "per_block": 1}, "화학", {"id": "경제", "blocks": ["A", "B"]}],
            "teachers": [{"id": "김민수", "courses": ["물리학", "화학"], "blocks": ["B"]},
                         {"id": "박지영", "courses": ["물리학"], "blocks": ["B"]},
                         {"id": "이수진", "courses": ["경제"], "blocks": ["C"]}],
            "students": [{"id": "1", "courses": ["물리학", "화학"]}, {"id": "2", "courses": ["물리학", "경제"]},
                         {"id": "3", "courses": ["물리학"]}]}"#,
    )
    .unwrap();
    let b = bound(&m).unwrap();
    assert_eq!(
        b.messages(&m),
        [
            "1: 고른 과목 2개 중 서로 다른 블록에 넣을 수 있는 것은 1개뿐 (1개는 조정 필요, 물리학은 교사가 올 수 있는 B 블록에만, 화학은 교사가 올 수 있는 B 블록에만)",
            "물리학: 3명이 골랐지만 교사가 올 수 있는 블록이 B뿐이라 열 수 있는 반의 자리는 2명뿐 (1명은 조정 필요)",
            "경제: 1명이 골랐지만 가르칠 교사가 이 과목의 블록(A, B)에 올 수 없어 반을 열 수 없음 (1명은 조정 필요)"
        ]
    );
    // student sum 1 + 경제 1; course sum 물리학 1 + 경제 1
    assert_eq!(b.drops, 2);
    let (w, _) = encode(&m).unwrap();
    assert_eq!(solve(&w, &[], None).cost, Some(2));
    // without the blocks the teachers come to, nothing has to give
    let mut free = m.clone();
    for t in &mut free.teachers {
        t.blocks = vec![0, 1, 2];
    }
    assert_eq!(bound(&free).unwrap().drops, 0);
    let (w, _) = encode(&free).unwrap();
    assert_eq!(solve(&w, &[], None).cost, Some(0));
}

#[test]
fn bound_with_teachers_of_several_courses() {
    // 박강사 alone teaches 물리학 and 지구과학 and comes in block A only: one section of the
    // two, though each course alone could have it.
    let m = Model::from_json(
        r#"{"blocks": ["A", "B", "C"],
            "courses": ["물리학", "지구과학", "경제"],
            "teachers": [{"id": "박강사", "courses": ["물리학", "지구과학"], "blocks": ["A"]},
                         {"id": "이수진", "courses": ["경제"]}],
            "students": [{"id": "1", "courses": ["물리학", "경제"]}, {"id": "2", "courses": ["물리학"]},
                         {"id": "3", "courses": ["물리학"]}, {"id": "4", "courses": ["지구과학", "경제"]},
                         {"id": "5", "courses": ["지구과학"]}]}"#,
    )
    .unwrap();
    let b = bound(&m).unwrap();
    assert_eq!(
        b.messages(&m),
        [
            "박강사가 맡는 물리학, 지구과학은 반을 합쳐 1개까지 열 수 있는데 (박강사 A 블록에만 와서 1개), 신청 인원대로 열려면 반이 2개 필요해요. 반 1개를 줄이면 가장 적게 빠지는 경우에도 2명이 빠져요 (지구과학 반 1→0개 2명)"
        ]
    );
    assert_eq!(b.drops, 2);
    let (w, _) = encode(&m).unwrap();
    assert_eq!(solve(&w, &[], None).cost, Some(2));
    assert!(blockmodel::json::to_string(&b.to_value(&m)).contains(r#""kind":"staff""#));

    // 김민수 may take one section and teaches 물리학 and 화학; 박지영 teaches 화학 and comes in
    // B only: two sections, but 화학's three takers need two of their own (two seats each).
    let m = Model::from_json(
        r#"{"blocks": ["A", "B", "C"],
            "courses": ["물리학", {"id": "화학", "max": 2}],
            "teachers": [{"id": "김민수", "courses": ["물리학", "화학"], "max": 1},
                         {"id": "박지영", "courses": ["화학"], "blocks": ["B"]}],
            "students": [{"id": "1", "courses": ["물리학"]}, {"id": "2", "courses": ["물리학"]},
                         {"id": "3", "courses": ["화학"]}, {"id": "4", "courses": ["화학"]},
                         {"id": "5", "courses": ["화학"]}]}"#,
    )
    .unwrap();
    let b = bound(&m).unwrap();
    assert_eq!(
        b.messages(&m),
        [
            "김민수, 박지영이 맡는 물리학, 화학은 반을 합쳐 2개까지 열 수 있는데 (김민수 최대 1개, 박지영 B 블록에만 와서 1개), 신청 인원대로 열려면 반이 3개 필요해요. 반 1개를 줄이면 가장 적게 빠지는 경우에도 1명이 빠져요 (화학 반 2→1개 1명)"
        ]
    );
    assert_eq!(b.drops, 1);
    let (w, _) = encode(&m).unwrap();
    assert_eq!(solve(&w, &[], None).cost, Some(1));
    // with 김민수 free to take two, nothing has to give
    let mut free = m.clone();
    free.teachers[0].max = None;
    assert_eq!(bound(&free).unwrap().drops, 0);
    let (w, _) = encode(&free).unwrap();
    assert_eq!(solve(&w, &[], None).cost, Some(0));
}
