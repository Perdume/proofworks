//! Exam timetables: random small weeks against every timetable there is (the encoding's
//! cost is the checker's on every timetable; the solver finds the optimum; the reasons never
//! claim too much), the reasons word for word, a made-up school after its block plan, a
//! start timetable as the floor, a school whose courses run in two blocks (the annealing
//! phase against plain linear search), and JSON round trips.

mod common;

use std::time::Instant;

use blockplan::exam::{
    Day, Exam, ExamDraft, ExamModel, ExamOptions, ExamSolved, Slot, Taker, Timetable, bound, check, draft, encode,
    solve,
};
use blockplan::solve::{SolveOptions, Status};
use common::*;
use satkit::maxsat::{self, Algorithm, Hooks, Options};

fn polls(n: u64) -> ExamOptions {
    ExamOptions { seconds: 600.0, polls: Some(n), start: None }
}

/// Solve, checking every timetable reported along the way.
fn run(m: &ExamModel, o: &ExamOptions) -> (ExamSolved, Vec<u64>) {
    let t0 = Instant::now();
    let mut now = || t0.elapsed().as_secs_f64() * 1000.0;
    let mut seen = Vec::new();
    let s = solve(m, o, &mut now, &mut |c, t| {
        let r = check(m, t);
        assert!(r.feasible(), "{:?}", r.messages(m));
        assert_eq!(r.cost, c);
        seen.push(c);
    });
    if let Some(t) = &s.timetable {
        let r = check(m, t);
        assert!(r.feasible());
        assert_eq!(Some(r.cost), s.cost);
        assert_eq!(s.report.as_ref(), Some(&r));
        assert!(s.lower_bound <= r.cost);
        assert!(s.bound.cost <= s.lower_bound);
        assert_eq!(seen.last().copied(), s.cost, "the last timetable reported is the answer");
        assert!(seen.windows(2).all(|w| w[0] > w[1]), "each report is better: {seen:?}");
    }
    (s, seen)
}

/// Every timetable of the week, in order.
fn every(m: &ExamModel, mut f: impl FnMut(&Timetable)) {
    let slots = m.slots();
    let opts: Vec<Vec<Slot>> =
        (0..m.exams.len()).map(|e| slots.iter().copied().filter(|&s| m.allows(e, s)).collect()).collect();
    let mut idx = vec![0usize; m.exams.len()];
    loop {
        f(&Timetable { at: idx.iter().enumerate().map(|(e, &i)| Some(opts[e][i])).collect() });
        let mut k = 0;
        loop {
            if k == idx.len() {
                return;
            }
            idx[k] += 1;
            if idx[k] < opts[k].len() {
                break;
            }
            idx[k] = 0;
            k += 1;
        }
    }
}

fn random_week(rng: &mut Rng) -> ExamModel {
    let nd = 1 + rng.below(3) as usize;
    let days: Vec<Day> =
        (0..nd).map(|d| Day { name: format!("{}일", d + 1), periods: 1 + rng.below(3) as u32 }).collect();
    let most = days.iter().map(|d| d.periods).max().unwrap();
    let ne = 1 + rng.below(5) as usize;
    let exams: Vec<Exam> = (0..ne)
        .map(|e| {
            let day = (rng.below(6) == 0).then(|| rng.below(nd as u64) as usize);
            let lim = day.map_or(most, |d| days[d].periods);
            let period = (rng.below(6) == 0).then(|| 1 + rng.below(u64::from(lim)) as u32);
            Exam { id: format!("과목{e}"), day, period }
        })
        .collect();
    let ns = 1 + rng.below(8) as usize;
    let students = (0..ns)
        .map(|s| {
            let mut pool: Vec<usize> = (0..ne).collect();
            let k = rng.below(ne as u64 + 1) as usize;
            let mut mine = Vec::new();
            for _ in 0..k {
                let i = rng.below(pool.len() as u64) as usize;
                mine.push(pool.swap_remove(i));
            }
            Taker { id: format!("{}", 20101 + s), name: String::new(), exams: mine }
        })
        .collect();
    let max_per_day = 1 + rng.below(u64::from(most)) as u32;
    let easy_per_day = rng.below(u64::from(max_per_day) + 1) as u32;
    ExamModel { title: String::from("무작위"), days, exams, students, max_per_day, easy_per_day }
}

#[test]
fn random_weeks_against_every_timetable() {
    let mut rng = Rng::new(7);
    let (mut none, mut exact, mut heavy, mut said_none) = (0, 0, 0, 0);
    let n = 600;
    for i in 0..n {
        let m = random_week(&mut rng);
        assert_eq!(ExamModel::from_value(&m.to_value()).unwrap(), m, "round trip {i}");
        let enc = encode(&m);
        let mut best: Option<u64> = None;
        every(&m, |t| {
            let r = check(&m, t);
            // The encoding agrees with the checker on every timetable.
            assert_eq!(enc.wcnf.cost(&enc.bits(t)), r.feasible().then_some(r.cost), "week {i}: {:?}", t.at);
            assert_eq!(enc.decode(&enc.bits(t)), *t);
            assert_eq!(Timetable::from_value(&m, &blockmodel::json::obj([("exams", t.to_value(&m))])).unwrap(), *t);
            if r.feasible() && best.is_none_or(|b| r.cost < b) {
                best = Some(r.cost);
            }
        });
        let b = bound(&m);
        let (s, _) = run(&m, &polls(50_000));
        match best {
            None => {
                none += 1;
                said_none += usize::from(b.none);
                assert_eq!(s.status, Status::NoPlan, "week {i}");
            }
            Some(opt) => {
                assert!(!b.none, "week {i}: the reasons say no timetable, but one costs {opt}");
                assert!(b.cost <= opt, "week {i}: bound {} above the optimum {opt}", b.cost);
                assert_eq!(s.status, Status::Optimal, "week {i}");
                assert_eq!(s.cost, Some(opt), "week {i}");
                exact += usize::from(b.cost == opt);
                heavy += usize::from(opt > 0);
            }
        }
    }
    println!(
        "exam: {n} random weeks against every timetable: {none} without one ({said_none} said so before solving), {} solved to the optimum ({heavy} with heavy days, bound exact on {exact})",
        n - none
    );
}

fn week(days: &[(&str, u32)], exams: &[&str], students: &[(&str, &[&str])], max: u32, easy: u32) -> ExamModel {
    let v = blockmodel::json::parse(&format!(
        r#"{{"title":"시험","days":[{}],"max_per_day":{max},"easy_per_day":{easy},"exams":[{}],"students":[{}]}}"#,
        days.iter().map(|(n, p)| format!(r#"{{"name":"{n}","periods":{p}}}"#)).collect::<Vec<_>>().join(","),
        exams.iter().map(|e| format!(r#"{{"id":"{e}"}}"#)).collect::<Vec<_>>().join(","),
        students
            .iter()
            .map(|(id, ex)| format!(
                r#"{{"id":"{id}","name":"학생","exams":[{}]}}"#,
                ex.iter().map(|e| format!("\"{e}\"")).collect::<Vec<_>>().join(",")
            ))
            .collect::<Vec<_>>()
            .join(",")
    ))
    .unwrap();
    ExamModel::from_value(&v).unwrap()
}

#[test]
fn reasons_word_for_word() {
    // Five exams for one student in two days of two periods, at most two a day.
    let m = week(
        &[("월", 2), ("화", 2)],
        &["국어", "수학", "영어", "물리학", "화학"],
        &[("20101", &["국어", "수학", "영어", "물리학", "화학"])],
        2,
        2,
    );
    let b = bound(&m);
    assert!(b.none);
    assert_eq!(
        b.messages(&m),
        [
            "20101 학생: 시험이 5과목인데 하루 최대 2과목씩 2일이면 4과목까지라 시간표가 없어요",
            "과목 5개(국어, 수학, 영어, 물리학, 화학)는 둘씩 모두 함께 보는 학생이 있어 서로 다른 시간이 5개 필요한데, 시험 시간은 4개뿐이에요"
        ]
    );
    // Two exams fixed to the same period with a student in both.
    let mut m =
        week(&[("월", 2)], &["국어", "수학"], &[("20101", &["국어", "수학"]), ("20102", &["국어", "수학"])], 2, 2);
    m.exams[0].day = Some(0);
    m.exams[0].period = Some(1);
    m.exams[1].day = Some(0);
    m.exams[1].period = Some(1);
    let b = bound(&m);
    assert!(b.none);
    assert_eq!(b.messages(&m), ["국어와 수학을 둘 다 월 1교시에 정했는데 함께 보는 학생이 2명 있어요"]);
    // Heavy days: four exams in two days, two a day are easy, three allowed.
    let m = week(
        &[("월", 3), ("화", 3)],
        &["국어", "수학", "영어", "물리학", "화학"],
        &[
            ("20101", &["국어", "수학", "영어", "물리학", "화학"]),
            ("20102", &["국어", "수학", "영어", "물리학", "화학"]),
            ("20103", &["국어", "수학"]),
        ],
        3,
        2,
    );
    let b = bound(&m);
    assert!(!b.none);
    assert_eq!(b.cost, 2);
    assert_eq!(
        b.messages(&m),
        [
            "시험이 5과목인 학생 2명은 2일 동안 하루 2과목까지 보면 4과목만 볼 수 있어서, 한 사람에 1과목씩은 하루 2과목을 넘겨 봐요 (모두 2)"
        ]
    );
    let (s, _) = run(&m, &polls(10_000));
    assert_eq!((s.status, s.cost), (Status::Optimal, Some(2)));
    // The checker's words for a timetable edited by hand.
    let t = Timetable::parse(
        &m,
        r#"{"exams":[{"exam":"국어","day":"월","period":1},{"exam":"수학","day":"월","period":1},{"exam":"영어","day":"월","period":2},{"exam":"물리학","day":"월","period":3}]}"#,
    )
    .unwrap();
    let r = check(&m, &t);
    assert_eq!(
        r.messages(&m),
        [
            "화학: 시험 시간이 없어요",
            "월 1교시: 국어와 수학을 함께 보는 학생 3명이 같은 시간에 두 시험을 봐요 (20101 학생, 20102 학생, 20103 학생)",
            "20101 학생: 월에 시험이 4과목이라 하루 최대 3과목을 넘어요 (국어, 수학, 영어, 물리학)",
            "20102 학생: 월에 시험이 4과목이라 하루 최대 3과목을 넘어요 (국어, 수학, 영어, 물리학)"
        ]
    );
    // Bad input in plain Korean.
    for (bad, want) in [
        (r#"{"days":[]}"#, "days: 시험 날이 하루도 없어요"),
        (r#"{"days":[{"name":"월"}],"exams":[{"id":"국어","day":"화"}]}"#, "exams[0].day: '화'은(는) 시험 날에 없어요"),
        (
            r#"{"days":[{"name":"월","periods":2}],"exams":[{"id":"국어","day":"월","period":3}]}"#,
            "exams[0].period: 월에는 2교시까지만 있어요",
        ),
        (
            r#"{"days":[{"name":"월"}],"exams":["국어"],"students":[{"id":"1","exams":["수학"]}]}"#,
            "students[0].exams[0]: '수학'은(는) 과목 목록에 없어요",
        ),
    ] {
        assert_eq!(ExamModel::parse(bad).unwrap_err(), want);
    }
}

#[test]
fn school_after_its_block_plan() {
    // Each course in one block (선택군), as schools that want short exam weeks do: courses
    // of a block share no student.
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
    // From the plan: only the courses each student was placed in.
    let m = draft(&p, Some(&plan), &ExamDraft::default()).unwrap();
    assert_eq!(m.days.len(), 3, "five exams at two a day take three days");
    assert_eq!(m.days.iter().map(|d| d.periods).collect::<Vec<_>>(), [3, 3, 3]);
    let placed: usize = m.students.iter().map(|s| s.exams.len()).sum();
    assert_eq!(placed + plan.dropped.len(), 240 * 5);
    let b = bound(&m);
    let (s, seen) = run(&m, &polls(20_000));
    assert_eq!(s.status, Status::Optimal, "{:?}", s.bound.messages(&m));
    println!(
        "exam: school 240x5 after its block plan ({} exams, 9 periods): {} exam days over two a day at the optimum (bound {}, largest set sharing students {}), {} timetables on the way, {} variables, {:.0} ms",
        m.exams.len(),
        s.cost.unwrap(),
        b.cost,
        b.clique.len(),
        seen.len(),
        s.size.0,
        s.elapsed_ms
    );
    // Fix the exam with the most takers in the last period of the last day: from the
    // timetable found, the answer is no worse.
    let t = s.timetable.unwrap();
    let mut fixed = m.clone();
    let takers = fixed.takers();
    let e = (0..fixed.exams.len()).max_by_key(|&e| takers[e].len()).unwrap();
    let at = t.at[e].unwrap();
    fixed.exams[e].day = Some(at.day);
    fixed.exams[e].period = Some(at.period);
    let (again, _) = run(&fixed, &ExamOptions { start: Some(t.clone()), ..polls(2_000) });
    assert_eq!(again.started, s.cost);
    assert!(again.cost <= s.cost);
    assert_eq!(again.timetable.unwrap().at[e], Some(at));
    // A start that no longer fits is set aside.
    fixed.exams[e].period = Some(if at.period == 1 { 2 } else { 1 });
    let (fresh, _) = run(&fixed, &ExamOptions { start: Some(t), ..polls(2_000) });
    assert_eq!(fresh.started, None);
    // From the registration instead: every chosen course.
    let all = draft(
        &p,
        None,
        &ExamDraft {
            days: vec![String::from("12/15(화)"), String::from("12/16(수)"), String::from("12/17(목)")],
            skip: vec![String::from("미술 창작")],
            ..ExamDraft::default()
        },
    )
    .unwrap();
    assert_eq!(all.days[0].name, "12/15(화)");
    assert!(!all.exams.iter().any(|x| x.id == "미술 창작"));
    assert_eq!(ExamModel::from_value(&all.to_value()).unwrap(), all);
    // Exams everyone sits (공통과목): two new ones, and an elective made everyone's. Each needs
    // a period of its own, so the default week grows, and the timetable keeps them alone.
    let first = m.exams[0].id.clone();
    let names = [String::from("문학"), String::from("영어Ⅰ"), first.clone(), String::from(" 문학 ")];
    let with = draft(&p, Some(&plan), &ExamDraft { common: names.to_vec(), ..ExamDraft::default() }).unwrap();
    assert_eq!(with.exams.len(), m.exams.len() + 2);
    let takers = with.takers();
    let everyone: Vec<usize> =
        ["문학", "영어Ⅰ", first.as_str()].iter().map(|n| with.exams.iter().position(|x| x.id == *n).unwrap()).collect();
    for &e in &everyone {
        assert_eq!(takers[e].len(), with.students.len());
    }
    assert!(with.days.len() >= m.days.len());
    let (sw, _) = run(&with, &polls(20_000));
    let tw = sw.timetable.unwrap();
    for &e in &everyone {
        assert!(
            (0..with.exams.len()).all(|o| o == e || tw.at[o] != tw.at[e]),
            "{} shares its period",
            with.exams[e].id
        );
    }
    assert_eq!(ExamModel::from_value(&with.to_value()).unwrap(), with);
}

/// A school whose popular courses also run in a second block, as a course with many
/// sections does: six blocks of four courses, each student in one course per block (the
/// first course of a block three times as popular), the first course of blocks 0, 1 and 2
/// offered again in the next block, and two exams everyone sits; four days of three periods.
fn spread_school(students: usize, seed: u64) -> ExamModel {
    let mut rng = Rng::new(seed);
    let name = |b: usize, c: usize| format!("과목{b}{}", char::from(b'A' + c as u8));
    let mut offer: Vec<Vec<String>> = (0..6).map(|b| (0..4).map(|c| name(b, c)).collect()).collect();
    for b in 0..3 {
        let first = offer[b][0].clone();
        offer[b + 1].push(first);
    }
    let mut ids: Vec<String> = offer.iter().flatten().cloned().collect();
    ids.sort();
    ids.dedup();
    ids.extend([String::from("문학"), String::from("영어Ⅰ")]);
    let pos = |x: &str| ids.iter().position(|y| y == x).unwrap();
    let takers = (0..students)
        .map(|s| {
            let mut mine: Vec<usize> = Vec::new();
            for list in &offer {
                let open: Vec<usize> = list.iter().map(|c| pos(c)).filter(|e| !mine.contains(e)).collect();
                let weight: Vec<u64> = open.iter().map(|&e| if ids[e].ends_with('A') { 3 } else { 1 }).collect();
                let mut r = rng.below(weight.iter().sum());
                let mut pick = open.len() - 1;
                for (i, &w) in weight.iter().enumerate() {
                    if r < w {
                        pick = i;
                        break;
                    }
                    r -= w;
                }
                mine.push(open[pick]);
            }
            mine.extend([pos("문학"), pos("영어Ⅰ")]);
            Taker { id: format!("2{:02}{:02}", s / 30 + 1, s % 30 + 1), name: String::new(), exams: mine }
        })
        .collect();
    ExamModel {
        title: String::from("두 블록에 열린 과목"),
        days: (1..=4).map(|d| Day { name: format!("{d}일차"), periods: 3 }).collect(),
        exams: ids.iter().map(|id| Exam { id: id.clone(), day: None, period: None }).collect(),
        students: takers,
        max_per_day: 3,
        easy_per_day: 2,
    }
}

#[test]
fn spread_courses_need_the_annealing() {
    // Their takers sit beside nearly every other exam, so the week cannot give everyone two
    // exams a day; the annealing phase finds far better timetables than linear search alone
    // with the same budget, and every one it reports is checked.
    let m = spread_school(400, 11);
    assert!(!bound(&m).none);
    let budget = 5_000;
    let (s, seen) = run(&m, &polls(budget));
    let cost = s.cost.unwrap();
    let enc = encode(&m);
    let mut n = 0u64;
    let mut stop = || {
        n += 1;
        n >= budget
    };
    let o = Options { algorithm: Algorithm::Linear, ..Options::default() };
    let r = maxsat::solve(&enc.wcnf, &o, &mut Hooks { terminate: Some(&mut stop), improved: None });
    let linear = check(&m, &enc.decode(&r.model)).cost;
    println!(
        "exam: 400 students, 6 blocks with 3 courses in two, 2 exams for everyone, 4 days of 3 periods: {cost} exams over two a day ({} timetables on the way, lower bound {}) where plain linear search with the same budget ends at {linear}; {:.0} ms",
        seen.len(),
        s.lower_bound,
        s.elapsed_ms
    );
    assert!(cost * 4 < linear * 3, "{cost} against linear search's {linear}");
    // The same budget gives the same timetable.
    let (again, _) = run(&m, &polls(budget));
    assert_eq!(again.timetable, s.timetable);
    assert_eq!(again.improvements, s.improvements);
}

#[test]
fn too_few_periods_says_why() {
    // 20 electives, 5 each, in two days of two periods.
    let p = project_for(&kids(32, 120, 5), 6, 10);
    let m = draft(&p, None, &ExamDraft { day_count: 2, periods: Some(2), ..ExamDraft::default() }).unwrap();
    let b = bound(&m);
    assert!(b.none);
    let (s, _) = run(&m, &polls(2_000));
    assert_eq!(s.status, Status::NoPlan);
    assert!(s.bound.messages(&m).iter().any(|x| x.contains("시간표가 없어요") || x.contains("뿐이에요")));
}
