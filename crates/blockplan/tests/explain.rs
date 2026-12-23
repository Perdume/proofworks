//! Every kind of reason for a left-out choice, on a small plan made by hand.

use blockmodel::{Model, Plan, check};
use blockplan::explain::{Move, advice, explain};

const MODEL: &str = r#"{
  "blocks": ["A", "B", "C"],
  "courses": [
    {"id": "물리학", "max": 2},
    {"id": "지리", "min": 3},
    {"id": "화학", "sections": {"max": 2}},
    "생명과학",
    "경제"
  ],
  "students": [
    {"id": "x", "courses": ["물리학", "화학", "지리"]},
    {"id": "p1", "courses": ["물리학"]},
    {"id": "p2", "courses": ["물리학"]},
    {"id": "z", "courses": ["화학", "생명과학"]},
    {"id": "q", "courses": ["화학"]},
    {"id": "r", "courses": ["화학"]},
    {"id": "t", "courses": ["생명과학"]},
    {"id": "u", "courses": ["경제"]},
    {"id": "w", "courses": ["경제"]}
  ]
}"#;

const PLAN: &str = r#"{
  "sections": [
    {"course": "물리학", "block": "A", "students": ["p1", "p2"]},
    {"course": "화학", "block": "B", "students": ["x", "z", "q"]},
    {"course": "생명과학", "block": "B", "students": ["t"]},
    {"course": "화학", "block": "C", "students": ["r"]},
    {"course": "경제", "block": "C", "students": ["u"]}
  ],
  "dropped": [
    {"student": "x", "course": "물리학"},
    {"student": "x", "course": "지리"},
    {"student": "z", "course": "생명과학"},
    {"student": "w", "course": "경제"}
  ]
}"#;

#[test]
fn reasons() {
    let m = Model::from_json(MODEL).unwrap();
    let plan = Plan::from_json(&m, PLAN).unwrap();
    let r = check(&m, &plan).unwrap();
    assert!(r.feasible(), "{:?}", r.violations);
    assert_eq!(r.cost, 4);
    let whys = explain(&m, &plan);
    assert_eq!(whys.len(), 4);
    let c = |n: &str| m.course_index(n).unwrap();
    let b = |n: &str| m.block_index(n).unwrap();

    // A full section.
    let w = &whys[0];
    assert_eq!(w.reason, "A 블록 반은 다 참 (2/2명)");
    assert_eq!(w.fits, None);
    assert!(w.moves.is_empty());
    assert_eq!(w.free_blocks, [b("A"), b("C")]);
    assert_eq!(w.instead, [(c("경제"), b("C"), None)]);
    assert_eq!(advice(&m, w), "대신 들을 수 있는 과목: 경제(C 블록)");

    // A course that did not open.
    let w = &whys[1];
    assert_eq!(w.reason, "반이 열리지 않았어요: 고른 학생이 1명뿐이라 반의 최소 인원 3명이 안 돼요");

    // A clash, with a move that makes room.
    let w = &whys[2];
    assert_eq!(w.reason, "B 블록은 화학 수업");
    assert_eq!(w.moves, [Move { course: c("화학"), from: b("B"), to: b("C") }]);
    assert_eq!(advice(&m, w), "화학을 C 블록으로 옮기면 B 블록에 넣을 수 있어요");

    // A seat the plan already has.
    let w = &whys[3];
    assert_eq!(w.reason, "C 블록에 자리가 있음");
    assert_eq!(w.fits, Some(b("C")));
    assert_eq!(advice(&m, w), "C 블록에 바로 넣을 수 있어요");
}

#[test]
fn no_move_that_would_empty_a_section() {
    // z's 화학 is the only student in its B section with min 1: moving it would leave the
    // section empty, so no move is offered.
    let m = Model::from_json(
        r#"{"blocks": ["A", "B"], "courses": [{"id": "화학", "sections": {"max": 2}}, "생명과학"],
            "students": [{"id": "z", "courses": ["화학", "생명과학"]}, {"id": "r", "courses": ["화학"]},
                         {"id": "t", "courses": ["생명과학"]}]}"#,
    )
    .unwrap();
    let plan = Plan::from_json(
        &m,
        r#"{"sections": [{"course": "화학", "block": "A", "students": ["z"]},
                         {"course": "생명과학", "block": "A", "students": ["t"]},
                         {"course": "화학", "block": "B", "students": ["r"]}],
            "dropped": [{"student": "z", "course": "생명과학"}]}"#,
    )
    .unwrap();
    let whys = explain(&m, &plan);
    assert_eq!(whys[0].reason, "A 블록은 화학 수업");
    assert!(whys[0].moves.is_empty());
    assert_eq!(advice(&m, &whys[0]), "빈 블록에 자리가 있는 다른 과목이 없어요");
}

#[test]
fn special_rooms_in_use() {
    // One 과학실 for 물리학, 화학 and 생명과학, in use in every block: x's 물리학 meets only in
    // A (where x has 경제), and y's 생명과학 never opened.
    let m = Model::from_json(
        r#"{"blocks": ["A", "B", "C"],
            "courses": [{"id": "물리학", "max": 2}, {"id": "화학", "max": 2}, "생명과학", "경제"],
            "rules": [{"type": "rooms", "name": "과학실", "rooms": 1, "courses": ["물리학", "화학", "생명과학"]}],
            "students": [{"id": "x", "courses": ["물리학", "경제"]}, {"id": "p1", "courses": ["물리학"]},
                         {"id": "p2", "courses": ["물리학"]}, {"id": "q", "courses": ["화학"]},
                         {"id": "r", "courses": ["화학"]}, {"id": "s", "courses": ["화학"]},
                         {"id": "y", "courses": ["생명과학"]}]}"#,
    )
    .unwrap();
    let plan = Plan::from_json(
        &m,
        r#"{"sections": [
              {"course": "물리학", "block": "A", "students": ["p1", "p2"]},
              {"course": "경제", "block": "A", "students": ["x"]},
              {"course": "화학", "block": "B", "students": ["q", "r"]},
              {"course": "화학", "block": "C", "students": ["s"]}],
            "dropped": [{"student": "x", "course": "물리학"}, {"student": "y", "course": "생명과학"}]}"#,
    )
    .unwrap();
    let r = check(&m, &plan).unwrap();
    assert!(r.feasible(), "{:?}", r.violations);
    let whys = explain(&m, &plan);
    let reasons: Vec<&str> = whys.iter().map(|w| w.reason.as_str()).collect();
    assert_eq!(
        reasons,
        [
            "A 블록은 경제 수업, B, C 블록은 과학실 1개 모두 사용 중",
            "반이 열리지 않았어요: 고른 학생 1명의 반을 여는 것보다 열지 않는 편성이 조정이 적었어요 (A, B, C 블록은 과학실 1개 모두 사용 중)"
        ]
    );
}

#[test]
fn teachers_who_do_not_come() {
    // 물리학's teacher 박 comes on A's and B's days only: x (경제 in A) is free in B and C, and
    // 박 never comes in C. 화학's teachers: 김 (also 지구과학, which 김 teaches in A) and 이,
    // who comes in B only; y (지리 in C) is free in A, where 김 teaches another section.
    let m = Model::from_json(
        r#"{"blocks": ["A", "B", "C"],
            "courses": [{"id": "물리학", "max": 2}, {"id": "화학", "max": 1}, "경제", "지리", "지구과학"],
            "teachers": [{"id": "박", "courses": ["물리학"], "blocks": ["A", "B"]},
                         {"id": "김", "courses": ["화학", "지구과학"], "max": 3},
                         {"id": "이", "courses": ["화학"], "blocks": ["B"]}],
            "students": [{"id": "x", "courses": ["물리학", "경제"]}, {"id": "p1", "courses": ["물리학"]},
                         {"id": "p2", "courses": ["물리학"]}, {"id": "q", "courses": ["화학"]},
                         {"id": "r", "courses": ["화학"]}, {"id": "y", "courses": ["화학", "지리"]},
                         {"id": "e", "courses": ["지구과학"]}]}"#,
    )
    .unwrap();
    let plan = Plan::from_json(
        &m,
        r#"{"sections": [
              {"course": "물리학", "block": "A", "teacher": "박", "students": ["p1", "p2"]},
              {"course": "경제", "block": "A", "students": ["x"]},
              {"course": "지구과학", "block": "A", "teacher": "김", "students": ["e"]},
              {"course": "화학", "block": "B", "teacher": "김", "students": ["q"]},
              {"course": "화학", "block": "B", "teacher": "이", "students": ["r"]},
              {"course": "지리", "block": "C", "students": ["y"]}],
            "dropped": [{"student": "x", "course": "물리학"}, {"student": "y", "course": "화학"}]}"#,
    )
    .unwrap();
    let r = check(&m, &plan).unwrap();
    assert!(r.feasible(), "{:?}", r.violations);
    let whys = explain(&m, &plan);
    let reasons: Vec<&str> = whys.iter().map(|w| w.reason.as_str()).collect();
    assert_eq!(
        reasons,
        [
            "A 블록은 경제 수업, C 블록엔 이 과목 교사가 오지 않음",
            "B 블록 반은 다 참 (2/2명), A 블록은 이 과목 교사가 모두 다른 반 수업 중"
        ]
    );
}
