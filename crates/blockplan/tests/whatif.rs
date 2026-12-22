//! What one change would buy (바꿔 보기): on small schools word for word (a section that needs
//! its own classroom, a bigger class, a section that needs a teacher: a new one, or one of
//! the course's with one more section; a teacher alone), choosing a plan's teachers again,
//! and on the made-up school, without and with teachers: every change only loosens the
//! settings (the plan on screen still fits, leaving out as many), its edit of the project
//! JSON gives exactly the settings it was solved with, every plan passes the checker, a plan
//! that does not need its change (with its teachers chosen again) counts for the unchanged
//! settings, and the JSON answer is the same twice and sorted by what each change buys.

mod common;

use std::time::Instant;

use blockmodel::json::{self, Value};
use blockmodel::{Model, Plan, check};
use blockplan::ops::whatif_op;
use blockplan::project::{self, Project};
use blockplan::solve::{SolveOptions, solve};
use blockplan::whatif::{Change, Staff, apply, barer, candidates, edit, effect, restaff, what_if};
use common::*;

fn loosened(m: &Model) -> Model {
    let mut j = m.clone();
    j.allow_drop = true;
    j
}

fn polls(n: u64) -> SolveOptions {
    SolveOptions { seconds: 600.0, polls: Some(n), start: None }
}

fn planned(m: &Model, budget: u64) -> Plan {
    let t0 = Instant::now();
    let mut now = || t0.elapsed().as_secs_f64() * 1000.0;
    solve(m, &polls(budget), &mut now, &mut |_, _| {}).unwrap().plan.unwrap()
}

/// 15 students take X and Y, 15 take Y and Z: Y needs one block to itself, so X and Z share
/// the other, and X (one section of 10) leaves 5 out.
fn small(rooms: bool) -> Project {
    let mut students = Vec::new();
    for i in 0..30 {
        let courses = if i < 15 { "[\"X\",\"Y\"]" } else { "[\"Y\",\"Z\"]" };
        students.push(format!("{{\"id\":\"2{i:04}\",\"courses\":{courses}}}"));
    }
    let blocks = if rooms { "[{\"id\":\"A\",\"rooms\":2},{\"id\":\"B\",\"rooms\":2}]" } else { "[\"A\",\"B\"]" };
    let text = format!(
        "{{\"title\":\"작은 학교\",\"blocks\":{blocks},\"courses\":[{{\"id\":\"X\",\"max\":10,\"sections\":1}},{{\"id\":\"Y\",\"max\":30}},{{\"id\":\"Z\",\"max\":30}}],\"students\":[{}]}}",
        students.join(",")
    );
    project::parse(&text).unwrap()
}

fn run(p: &Project, plan: &Plan, budget: u64, limit: usize) -> (blockplan::whatif::WhatIf, Vec<(usize, usize, u64)>) {
    let t0 = Instant::now();
    let mut now = || t0.elapsed().as_secs_f64() * 1000.0;
    let changes = candidates(&p.model, plan, limit);
    let mut heard = Vec::new();
    let w =
        what_if(&project::to_value(p), &p.model, plan, &changes, &polls(budget), &mut now, &mut |d, of, same, _| {
            heard.push((d, of, same))
        })
        .unwrap();
    (w, heard)
}

#[test]
fn small_schools_word_for_word() {
    // With two classrooms a block, a second X section has nowhere to meet: it comes with a
    // room in A, where the five left out are free (B holds their Y).
    let p = small(true);
    let plan = planned(&p.model, 4_000);
    assert_eq!(plan.dropped.len(), 5);
    let y = p.model.courses.iter().position(|c| c.id == "Y").unwrap();
    let a = 1 - plan.sections.iter().find(|s| s.course == y).unwrap().block;
    assert_eq!(
        candidates(&p.model, &plan, 8),
        [
            Change::Seat { course: 0, from: 10 },
            Change::Room { block: a, from: 2 },
            Change::Section { course: 0, from: 1, room: Some((a, 2)), staff: None },
        ]
    );
    let (w, heard) = run(&p, &plan, 4_000, 8);
    assert_eq!((w.before, w.same_cost), (5, 5));
    assert_eq!(heard, [(1, 4, 5), (2, 4, 5), (3, 4, 5), (4, 4, 5)]);
    let ab = &p.model.blocks[a].id;
    let lines: Vec<String> = w
        .ranked()
        .iter()
        .map(|t| format!("{}: {} → {:?}, {}", t.change.words(&t.model), w.same_cost, t.cost, effect(t)))
        .collect();
    assert_eq!(
        lines,
        [
            format!(
                "X 반 하나 더 (1개 → 2개), {ab} 블록 교실도 하나 더 (2개 → 3개): 5 → Some(0), X 반 2개({ab} 블록 2개), {ab} 블록 반 3개"
            ),
            String::from("X 반 정원 한 명 더 (10명 → 11명): 5 → Some(4), 11명인 X 반 1개"),
            format!(
                "{ab} 블록 교실 하나 더 (2개 → 3개): 5 → Some(5), 이 바꿈으로 조정을 더 줄이는 편성은 찾지 못했어요"
            ),
        ]
    );
    let gains: Vec<u64> = w.ranked().iter().map(|t| w.gain(t)).collect();
    assert_eq!(gains, [5, 1, 0]);

    // Without a room limit the second section is enough.
    let p = small(false);
    let plan = planned(&p.model, 4_000);
    let (w, _) = run(&p, &plan, 4_000, 8);
    let lines: Vec<String> =
        w.ranked().iter().map(|t| format!("{} {:?} {}", t.change.code(), t.cost, w.gain(t))).collect();
    assert_eq!(lines, ["section Some(0) 5", "seat Some(4) 1"]);
    let e = &w.ranked()[0].edit;
    assert_eq!(json::to_string(&e.to_value()), "[{\"course\":\"X\",\"set\":{\"sections\":{\"min\":1,\"max\":2}}}]");
}

/// A school of `blocks` with courses `courses` (JSON objects), teachers `teachers` (a JSON
/// array) and `groups` of students: (how many, their courses).
fn school(blocks: &str, courses: &str, teachers: &str, groups: &[(usize, &str)]) -> Project {
    let mut students = Vec::new();
    for &(n, cs) in groups {
        for _ in 0..n {
            students.push(format!("{{\"id\":\"2{:04}\",\"courses\":{cs}}}", students.len()));
        }
    }
    let text = format!(
        "{{\"title\":\"교사 학교\",\"blocks\":{blocks},\"courses\":{courses},\"teachers\":{teachers},\"students\":[{}]}}",
        students.join(",")
    );
    project::parse(&text).unwrap()
}

/// The ranked trials, word for word: words, the count before → after, what it does.
fn lines(w: &blockplan::whatif::WhatIf) -> Vec<String> {
    w.ranked()
        .iter()
        .map(|t| format!("{}: {} → {:?}, {}", t.change.words(&t.model), w.same_cost, t.cost, effect(t)))
        .collect()
}

#[test]
fn teachers_word_for_word() {
    // Two blocks, X (one section of 10) and Z share one, Y has the other to itself; the five
    // X takers left out are free only where X meets, and 김, X's one teacher, teaches it
    // there: a second section needs a new teacher.
    let x1 = r#"[{"id":"X","max":10,"sections":1},{"id":"Y","max":30},{"id":"Z","max":30}]"#;
    let kim = r#"[{"id":"김","courses":["X"]}]"#;
    let two: &[(usize, &str)] = &[(15, r#"["X","Y"]"#), (15, r#"["Y","Z"]"#)];
    let p = school(r#"["A","B"]"#, x1, kim, two);
    let plan = planned(&p.model, 4_000);
    assert_eq!(plan.dropped.len(), 5);
    let q = &p.model.blocks[plan.sections.iter().find(|s| s.course == 0).unwrap().block].id;
    let new = Staff::New { from: 1 };
    assert_eq!(
        candidates(&p.model, &plan, 8),
        [Change::Seat { course: 0, from: 10 }, Change::Section { course: 0, from: 1, room: None, staff: Some(new) }]
    );
    let (w, _) = run(&p, &plan, 4_000, 8);
    sound(&p, &plan, &w);
    assert_eq!(
        lines(&w),
        [
            format!(
                "X 반 하나 더 (1개 → 2개), X 교사도 한 명 더 (1명 → 2명): 5 → Some(0), X 반 2개({q} 블록 2개), 새 교사(X)는 {q} 블록"
            ),
            String::from("X 반 정원 한 명 더 (10명 → 11명): 5 → Some(4), 11명인 X 반 1개"),
        ]
    );
    let best = w.ranked()[0];
    assert_eq!(best.change.code(), "section_teacher");
    assert_eq!(
        json::to_string(&best.edit.to_value()),
        r#"[{"course":"X","set":{"sections":{"min":1,"max":2}}},{"teacher":"새 교사(X)","set":{"courses":["X"],"max":1}}]"#
    );
    // Its plan needs the new teacher: 김 cannot teach both sections in one block.
    assert!(restaff(&loosened(&p.model), best.plan.as_ref().unwrap()).is_none());

    // X may have two sections but 김 teaches one at most: the teacher alone.
    let x12 = r#"[{"id":"X","max":10,"sections":{"min":1,"max":2}},{"id":"Y","max":30},{"id":"Z","max":30}]"#;
    let p = school(r#"["A","B"]"#, x12, r#"[{"id":"김","courses":["X"],"max":1}]"#, two);
    let plan = planned(&p.model, 4_000);
    assert_eq!(plan.dropped.len(), 5);
    let q = &p.model.blocks[plan.sections.iter().find(|s| s.course == 0).unwrap().block].id;
    assert_eq!(
        candidates(&p.model, &plan, 8),
        [Change::Seat { course: 0, from: 10 }, Change::Teacher { course: 0, staff: new, room: None }]
    );
    let (w, _) = run(&p, &plan, 4_000, 8);
    sound(&p, &plan, &w);
    assert_eq!(
        lines(&w),
        [
            format!("X 교사 한 명 더 (1명 → 2명): 5 → Some(0), X 반 2개({q} 블록 2개), 새 교사(X)는 {q} 블록"),
            String::from("X 반 정원 한 명 더 (10명 → 11명): 5 → Some(4), 11명인 X 반 1개"),
        ]
    );
    assert_eq!(w.ranked()[0].change.code(), "teacher");

    // Three blocks: Y in A and W in B for everyone who takes them, V in C; ten take X with
    // Y and V (X only in B), five with Y and W (X only in C). X's one section of ten meets
    // in B, its five left out are free in C, where 김 (X, one section at most) is free: one
    // more section for 김.
    let three = r#"["A","B","C"]"#;
    let courses = |x: &str| {
        format!(r#"[{x},{{"id":"Y","blocks":["A"]}},{{"id":"W","blocks":["B"]}},{{"id":"V","blocks":["C"]}}]"#)
    };
    let kim1 = r#"[{"id":"김","courses":["X"],"max":1}]"#;
    let groups: &[(usize, &str)] = &[(10, r#"["X","Y","V"]"#), (5, r#"["X","Y","W"]"#)];
    let p = school(three, &courses(r#"{"id":"X","max":10,"sections":1}"#), kim1, groups);
    let plan = planned(&p.model, 4_000);
    assert_eq!(plan.dropped.len(), 5);
    let more = Staff::More { teacher: 0, from: 1 };
    assert_eq!(
        candidates(&p.model, &plan, 8),
        [Change::Seat { course: 0, from: 10 }, Change::Section { course: 0, from: 1, room: None, staff: Some(more) }]
    );
    let (w, _) = run(&p, &plan, 4_000, 8);
    sound(&p, &plan, &w);
    assert_eq!(
        lines(&w),
        [
            "X 반 하나 더 (1개 → 2개), 김 맡는 반도 하나 더 (1개 → 2개): 5 → Some(0), X 반 2개(B 블록, C 블록), 김 반 2개",
            "X 반 정원 한 명 더 (10명 → 11명): 5 → Some(5), 이 바꿈으로 조정을 더 줄이는 편성은 찾지 못했어요",
        ]
    );
    let best = w.ranked()[0];
    assert_eq!(best.change.code(), "section_load");
    assert_eq!(
        json::to_string(&best.edit.to_value()),
        r#"[{"course":"X","set":{"sections":{"min":1,"max":2}}},{"teacher":"김","set":{"max":2}}]"#
    );
    // ... and with two sections allowed already, 김's one more alone.
    let p = school(three, &courses(r#"{"id":"X","max":10,"sections":{"min":1,"max":2}}"#), kim1, groups);
    let plan = planned(&p.model, 4_000);
    assert_eq!(
        candidates(&p.model, &plan, 8),
        [Change::Seat { course: 0, from: 10 }, Change::Teacher { course: 0, staff: more, room: None }]
    );
    let (w, _) = run(&p, &plan, 4_000, 8);
    sound(&p, &plan, &w);
    assert_eq!(lines(&w)[0], "김 맡는 반 하나 더 (1개 → 2개): 5 → Some(0), 김 반 2개(X 2개)");
    assert_eq!(w.ranked()[0].change.code(), "load");
}

#[test]
fn part_time_teacher_word_for_word() {
    // Three blocks: Y in A and W in B for everyone who takes them, V in C, X in B or C; ten
    // take X with Y and V (X only in B), five with Y and W (X only in C). 김 teaches X (two
    // sections at most) but comes on A's and B's days only: X's five are left out, and 김
    // coming on C's day too seats them.
    let courses = r#"[{"id":"X","max":10,"sections":{"min":1,"max":2},"blocks":["B","C"]},{"id":"Y","blocks":["A"]},{"id":"W","blocks":["B"]},{"id":"V","blocks":["C"]}]"#;
    let kim = r#"[{"id":"김","courses":["X"],"max":2,"blocks":["A","B"]}]"#;
    let groups: &[(usize, &str)] = &[(10, r#"["X","Y","V"]"#), (5, r#"["X","Y","W"]"#)];
    let p = school(r#"["A","B","C"]"#, courses, kim, groups);
    let plan = planned(&p.model, 4_000);
    assert_eq!(plan.dropped.len(), 5);
    let come = Staff::Come { teacher: 0, block: 2 };
    assert_eq!(
        candidates(&p.model, &plan, 8),
        [Change::Seat { course: 0, from: 10 }, Change::Teacher { course: 0, staff: come, room: None }]
    );
    let (w, _) = run(&p, &plan, 4_000, 8);
    sound(&p, &plan, &w);
    assert_eq!(
        lines(&w),
        [
            "김 C 블록에도 수업 (A, B → A, B, C): 5 → Some(0), X 반 2개(B 블록, C 블록), 김은 C 블록 X",
            "X 반 정원 한 명 더 (10명 → 11명): 5 → Some(5), 이 바꿈으로 조정을 더 줄이는 편성은 찾지 못했어요",
        ]
    );
    let best = w.ranked()[0];
    assert_eq!(best.change.code(), "come");
    assert_eq!(best.change.words(&p.model), best.change.words(&best.model));
    assert_eq!(json::to_string(&best.edit.to_value()), r#"[{"teacher":"김","set":{"blocks":["A","B","C"]}}]"#);
    // Its plan needs 김 on C's day: the unchanged teachers cannot teach it.
    assert!(restaff(&loosened(&p.model), best.plan.as_ref().unwrap()).is_none());

    // With one section only, the section and 김's day come together.
    let one = courses.replace(r#""sections":{"min":1,"max":2}"#, r#""sections":1"#);
    let p = school(r#"["A","B","C"]"#, &one, kim, groups);
    let plan = planned(&p.model, 4_000);
    assert_eq!(
        candidates(&p.model, &plan, 8),
        [Change::Seat { course: 0, from: 10 }, Change::Section { course: 0, from: 1, room: None, staff: Some(come) }]
    );
    let (w, _) = run(&p, &plan, 4_000, 8);
    sound(&p, &plan, &w);
    assert_eq!(
        lines(&w)[0],
        "X 반 하나 더 (1개 → 2개), 김 C 블록에도 수업 (A, B → A, B, C): 5 → Some(0), X 반 2개(B 블록, C 블록), 김은 C 블록 X"
    );
    assert_eq!(w.ranked()[0].change.code(), "section_come");
}

#[test]
fn teachers_chosen_again() {
    // X has two teachers; a plan whose X section a third (a change's new teacher) teaches,
    // or that 김 teaches over 김's most, is a plan of the settings with their teachers.
    let x = r#"[{"id":"X","max":10,"sections":2},{"id":"Y","max":30},{"id":"Z","max":30}]"#;
    let two: &[(usize, &str)] = &[(15, r#"["X","Y"]"#), (15, r#"["Y","Z"]"#)];
    let p = school(r#"["A","B"]"#, x, r#"[{"id":"김","courses":["X","Z"],"max":1},{"id":"이","courses":["X"]}]"#, two);
    let m = loosened(&p.model);
    let plan = planned(&p.model, 4_000);
    assert!(check(&m, &plan).unwrap().feasible());
    let mut odd = plan.clone();
    for s in &mut odd.sections {
        if s.course == 0 {
            s.teacher = Some(2);
        }
    }
    assert!(!check(&m, &odd).unwrap().feasible());
    let again = restaff(&m, &odd).unwrap();
    let r = check(&m, &again).unwrap();
    assert!(r.feasible(), "{:?}", r.violations);
    assert_eq!(r.cost, check(&m, &plan).unwrap().cost);
    assert_eq!(blockplan::whatif::fits(&m, &odd), Some(again.clone()));
    // Only the teachers change.
    for (a, b) in again.sections.iter().zip(&plan.sections) {
        assert_eq!((a.course, a.block, &a.students), (b.course, b.block, &b.students));
    }
    // X's two sections in one block, Z's in it too: 이 takes one X, nobody the other.
    let mut crowded = plan.clone();
    let zb = crowded.sections.iter().find(|s| s.course == 2).unwrap().block;
    for s in &mut crowded.sections {
        if s.course == 0 {
            s.block = zb;
        }
    }
    let xs = crowded.sections.iter().filter(|s| s.course == 0).count();
    if xs == 2 {
        assert!(restaff(&m, &crowded).is_none());
    }
    // A course nobody teaches: no teacher.
    let mut named = plan.clone();
    for s in &mut named.sections {
        if s.course == 1 {
            s.teacher = Some(1);
        }
    }
    let again = restaff(&m, &named).unwrap();
    assert!(again.sections.iter().filter(|s| s.course == 1).all(|s| s.teacher.is_none()));
}

/// Every trial: the plan on screen fits the changed settings and costs the same there; the
/// edit of the JSON gives the settings solved with; the plan passes the checker under them;
/// a plan that does not need its change passes under the unchanged settings, one that does
/// not.
fn sound(p: &Project, plan: &Plan, w: &blockplan::whatif::WhatIf) {
    let m = &p.model;
    let before = check(&loosened(m), plan).unwrap();
    assert_eq!(before.cost, w.before);
    let pv = project::to_value(p);
    assert!(w.same_cost <= w.before);
    assert!(check(&loosened(m), &w.same).unwrap().feasible());
    assert_eq!(check(&loosened(m), &w.same).unwrap().cost, w.same_cost);
    for t in &w.trials {
        let (e, changed) = edit(&pv, m, t.change).unwrap();
        assert_eq!(e, t.edit);
        assert_eq!(changed, t.model);
        assert_eq!(Model::from_value(&apply(&pv, &t.edit)).unwrap(), t.model);
        let r = check(&loosened(&t.model), plan).unwrap();
        assert!(r.feasible(), "{}: the plan on screen does not fit: {:?}", t.change.words(m), r.violations);
        assert_eq!(r.cost, w.before);
        let tp = t.plan.as_ref().unwrap();
        let r = check(&loosened(&t.model), tp).unwrap();
        assert!(r.feasible());
        assert_eq!(Some(r.cost), t.cost);
        // without the change: as it is, or with its teachers chosen again
        let plain = check(&loosened(m), tp).unwrap().feasible();
        let again = restaff(&loosened(m), tp).is_some_and(|q| check(&loosened(m), &q).unwrap().feasible());
        assert_eq!(t.used, !(plain || again), "{}", t.change.words(m));
        if !t.used {
            assert!(t.cost.unwrap() >= w.same_cost, "a plan of the unchanged settings left out fewer than their best");
        } else {
            // It needs all its change: no barer change (that no other trial makes) fits it.
            for bare in barer(t.change) {
                let (e, bm) = edit(&pv, m, bare).unwrap();
                let fits = check(&loosened(&bm), tp).unwrap().feasible()
                    || restaff(&loosened(&bm), tp).is_some_and(|q| check(&loosened(&bm), &q).unwrap().feasible());
                assert!(
                    !fits || w.trials.iter().any(|u| u.edit == e),
                    "{}: its plan does not need all of it ({} is enough)",
                    t.change.words(m),
                    bare.words(m)
                );
            }
        }
    }
}

#[test]
fn made_up_school() {
    // 180 students choosing 5 of 20 courses, as many blocks as choices, eight classrooms a
    // block: the rooms are what leaves choices out.
    let p = project_for(&kids(14, 180, 5), 5, 8);
    let plan = planned(&p.model, 1_500);
    let t0 = Instant::now();
    let (w, heard) = run(&p, &plan, 1_000, 8);
    let ms = t0.elapsed().as_millis();
    sound(&p, &plan, &w);
    assert_eq!(w.trials.len(), 8);
    assert_eq!(heard.len(), 9);
    assert!(heard.windows(2).all(|x| x[1].2 <= x[0].2));
    let kinds: Vec<&str> = w.trials.iter().map(|t| t.change.code()).collect();
    assert!(kinds.contains(&"section_room") && kinds.contains(&"room") && kinds.contains(&"seat"), "{kinds:?}");
    // A section with its room whose plan uses only the room leaves out as many as that room.
    for t in &w.trials {
        if let Change::Section { course, from, room: Some((b, _)), .. } = t.change {
            let plan = t.plan.as_ref().unwrap();
            let open = plan.sections.iter().filter(|s| s.course == course).count();
            let alone =
                w.trials.iter().find(|u| u.change == Change::Room { block: b, from: p.model.blocks[b].rooms.unwrap() });
            if let (true, Some(alone)) = (open <= from as usize, alone) {
                assert_eq!(alone.cost, t.cost, "{} and {}", t.change.words(&p.model), alone.change.words(&p.model));
            }
        }
    }
    let best = w.ranked()[0];
    assert!(w.gain(best) >= 5, "{:?}", w.trials.iter().map(|t| (t.change, t.cost)).collect::<Vec<_>>());
    println!(
        "what-if: school 180x5 in 5 blocks of 8 rooms: {} left out, {} after searching as long, {} changes in {ms} ms, best {} ({} → {})",
        w.before,
        w.same_cost,
        w.trials.len(),
        best.change.words(&best.model),
        w.same_cost,
        best.cost.unwrap()
    );
    for t in w.ranked() {
        println!("  {} → {:?} gain {} ({})", t.change.words(&t.model), t.cost, w.gain(t), effect(t));
    }
}

#[test]
fn made_up_school_with_teachers() {
    // The made-up school with nine teachers, each of two or three courses with at most
    // four sections: their blocks clash and their loads fill, so changes of teachers come up.
    let mut p = project_for(&kids(7, 180, 5), 6, 8);
    let ids: Vec<String> = p.model.courses.iter().map(|c| c.id.clone()).collect();
    let mut teachers = Vec::new();
    for (k, group) in ids.chunks(2).enumerate() {
        let list: Vec<String> = group.iter().map(|c| format!("\"{c}\"")).collect();
        teachers.push(format!("{{\"id\":\"교사{}\",\"courses\":[{}],\"max\":4}}", k + 1, list.join(",")));
    }
    let mut v = project::to_value(&p);
    if let Value::Obj(f) = &mut v {
        f.retain(|(k, _)| k != "teachers");
        f.push((String::from("teachers"), json::parse(&format!("[{}]", teachers.join(","))).unwrap()));
    }
    p = project::parse(&json::to_string(&v)).unwrap();
    let plan = planned(&p.model, 2_000);
    let t0 = Instant::now();
    let (w, _) = run(&p, &plan, 400, 8);
    let ms = t0.elapsed().as_millis();
    sound(&p, &plan, &w);
    let kinds: Vec<&str> = w.trials.iter().map(|t| t.change.code()).collect();
    assert!(kinds.iter().any(|k| k.contains("teacher") || k.contains("load")), "no change of teachers among {kinds:?}");
    // each edit tried once (a teacher of two courses with choices left out: one row)
    for (i, a) in w.trials.iter().enumerate() {
        assert!(w.trials[..i].iter().all(|b| b.edit != a.edit), "{} twice", a.change.words(&p.model));
    }
    println!(
        "what-if with teachers: school 180x5 in 6 blocks, {} teachers: {} left out, {} after searching as long, {} changes ({kinds:?}) in {ms} ms",
        p.model.teachers.len(),
        w.before,
        w.same_cost,
        w.trials.len()
    );
    for t in w.ranked() {
        println!("  {} → {:?} gain {} ({})", t.change.words(&t.model), t.cost, w.gain(t), effect(t));
    }
}

fn field<'a>(v: &'a Value, path: &[&str]) -> &'a Value {
    path.iter().fold(v, |v, k| v.get(k).unwrap_or_else(|| panic!("no {k} in {}", json::to_string(v))))
}

fn int(v: &Value, path: &[&str]) -> i64 {
    match field(v, path) {
        Value::Int(n) => *n,
        x => panic!("{path:?} is {x:?}"),
    }
}

#[test]
fn json_answer() {
    let p = project_for(&kids(14, 180, 5), 5, 8);
    let plan = planned(&p.model, 1_500);
    let src = json::to_string(&project::to_value(&p));
    let opts = format!("{{\"plan\":{},\"polls\":600,\"limit\":3}}", plan.to_json(&p.model));
    let go = || {
        let mut now = || 0.0;
        let mut heard = Vec::new();
        let out = whatif_op(&src, &opts, &mut now, &mut |s| heard.push(json::parse(s).unwrap())).unwrap();
        (json::parse(&out).unwrap(), heard)
    };
    let (a, heard) = go();
    let (b, _) = go();
    assert_eq!(a, b, "the same answer twice");
    let Value::Arr(trials) = field(&a, &["trials"]) else { panic!() };
    assert_eq!(trials.len(), 3);
    assert_eq!(heard.len(), trials.len() + 1);
    assert_eq!(int(&heard[0], &["done"]), 1);
    assert_eq!(field(&heard[0], &["trial"]), &Value::Null);
    assert_eq!(int(heard.last().unwrap(), &["same"]), int(&a, &["same", "cost"]));
    let before = int(&a, &["before"]);
    assert_eq!(before as usize, plan.dropped.len());
    let gains: Vec<i64> = trials.iter().map(|t| int(t, &["gain"])).collect();
    assert!(gains.windows(2).all(|g| g[0] >= g[1]), "sorted by gain: {gains:?}");
    for t in trials {
        let has_plan = !matches!(field(t, &["plan"]), Value::Null);
        assert_eq!(has_plan, int(t, &["gain"]) > 0);
        if has_plan {
            // The plan is one of the project with the edit made, as the page will have it.
            let mut pv = project::to_value(&p);
            let Value::Arr(parts) = field(t, &["edit"]) else { panic!() };
            for part in parts {
                let (list, id) = match (part.get("course"), part.get("block"), part.get("teacher")) {
                    (Some(Value::Str(c)), _, _) => ("courses", c.clone()),
                    (_, Some(Value::Str(b)), _) => ("blocks", b.clone()),
                    (_, _, Some(Value::Str(t))) => ("teachers", t.clone()),
                    _ => panic!("edit {}", json::to_string(part)),
                };
                let Value::Obj(set) = field(part, &["set"]) else { panic!() };
                let e = blockplan::whatif::Edit { parts: vec![blockplan::whatif::Part { list, id, set: set.clone() }] };
                pv = apply(&pv, &e);
            }
            let changed = project::parse(&json::to_string(&pv)).unwrap();
            let r = blockplan::ops::check_op(&json::to_string(&pv), &json::to_string(field(t, &["plan"]))).unwrap();
            let r = json::parse(&r).unwrap();
            assert_eq!(int(&r, &["report", "hard"]), 0);
            assert_eq!(int(&r, &["report", "cost"]), int(t, &["cost"]));
            assert_eq!(changed.model.students.len(), p.model.students.len());
        }
    }
    let words = match field(&a, &["words"]) {
        Value::Str(s) => s.clone(),
        _ => panic!(),
    };
    assert!(words.starts_with("가장 많이 줄이는 것: ") || words == "하나씩 바꿔서는 조정이 줄지 않았어요", "{words}");
}

#[test]
fn nothing_to_try_and_refusals() {
    let p = small(false);
    let src = json::to_string(&project::to_value(&p));
    let mut now = || 0.0;
    let mut quiet = |_: &str| {};
    // no plan
    let e = whatif_op(&src, "{}", &mut now, &mut quiet).unwrap_err();
    assert_eq!(e, "편성이 없어요. 먼저 편성을 짜 주세요");
    // a plan that breaks a rule: eleven in X's one section of ten
    let mut plan = planned(&p.model, 4_000);
    let x = plan.sections.iter().position(|s| s.course == 0).unwrap();
    let (s, _) = plan.dropped.iter().copied().find(|d| d.1 == 0).unwrap();
    plan.dropped.retain(|d| *d != (s, 0));
    plan.sections[x].students.push(s);
    plan.sections[x].students.sort_unstable();
    let opts = format!("{{\"plan\":{},\"polls\":500}}", plan.to_json(&p.model));
    let e = whatif_op(&src, &opts, &mut now, &mut quiet).unwrap_err();
    assert_eq!(e, "지금 편성이 꼭 지킬 조건을 어겨요. 다시 짠 뒤에 바꿔 보세요");
    // nothing left out: nothing to try
    let mut q = p.clone();
    q.model.courses[0].max = Some(30);
    let src = json::to_string(&project::to_value(&q));
    let plan = planned(&q.model, 4_000);
    assert!(plan.dropped.is_empty());
    let opts = format!("{{\"plan\":{},\"polls\":500}}", plan.to_json(&q.model));
    let a = json::parse(&whatif_op(&src, &opts, &mut now, &mut quiet).unwrap()).unwrap();
    assert_eq!(json::to_string(field(&a, &["trials"])), "[]");
    assert_eq!(field(&a, &["words"]), &json::s("조정이 필요한 선택이 없어요"));
    assert_eq!(int(&a, &["before"]), 0);
}

#[test]
fn special_rooms_word_for_word() {
    // 물리학 (20 takers, sections of 10) and 화학 (10) share one 과학실 in two blocks: three
    // sections' worth, two lab sections, 10 left out; a second 과학실 seats everyone.
    let courses = r#"[{"id":"물리학","max":10},{"id":"화학","max":10}]"#;
    let mut p = school(r#"["A","B"]"#, courses, "[]", &[(20, r#"["물리학"]"#), (10, r#"["화학"]"#)]);
    let mut v = project::to_value(&p);
    if let Value::Obj(f) = &mut v {
        f.retain(|(k, _)| k != "rules");
        let lab = json::parse(r#"[{"type":"rooms","name":"과학실","rooms":1,"courses":["물리학","화학"]}]"#).unwrap();
        f.push((String::from("rules"), lab));
    }
    p = project::parse(&json::to_string(&v)).unwrap();
    let plan = planned(&p.model, 4_000);
    assert_eq!(plan.dropped.len(), 10);
    let lab = Change::Lab { rule: 0, from: 1 };
    assert!(candidates(&p.model, &plan, 8).contains(&lab));
    let (w, _) = run(&p, &plan, 4_000, 8);
    let t = w.trials.iter().find(|t| t.change == lab).unwrap();
    assert_eq!(t.change.words(&t.model), "과학실 하나 더 (1개 → 2개)");
    assert_eq!((t.cost, t.used), (Some(0), true));
    assert!(effect(t).starts_with("과학실 반이 2개인 블록: "), "{}", effect(t));
    assert_eq!(json::to_string(&t.edit.to_value()), r#"[{"rule":"과학실","set":{"rooms":2}}]"#);
    let changed = Model::from_value(&apply(&project::to_value(&p), &t.edit)).unwrap();
    assert_eq!(changed, t.model);
    assert!(matches!(&changed.rules[0], blockmodel::Rule::Rooms { rooms: 2, .. }));
    assert!(check(&t.model, t.plan.as_ref().unwrap()).unwrap().feasible());
    println!("special rooms: {}", lines(&w).join(" | "));
}
