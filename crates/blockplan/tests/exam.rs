//! Exam timetables: random small weeks against every timetable there is (the encoding's
//! cost is the checker's on every timetable; the solver finds the optimum; the reasons never
//! claim too much), the reasons word for word, a made-up school after its block plan, a
//! start timetable as the floor, a school whose courses run in two blocks (the annealing
//! phase against plain linear search), JSON round trips, and a school's grades merged into
//! one week.

mod common;

use std::time::Instant;

use blockplan::exam::{
    Day, Exam, ExamDraft, ExamModel, ExamOptions, ExamSolved, Slot, Taker, Timetable, bound, check, draft, encode,
    grade_of, merge, reshape, roster_week, solve,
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

/// A school's grades as one week: the exams of one name in two grades are two papers, named
/// after the grade, unless shared; two files of one grade share their papers; a student in
/// two weeks sits both lists; the days of a shorter week begin the longer's; fixed periods
/// stay; and what cannot be merged is refused in words.
#[test]
fn grades_merge_into_one_week() {
    let d3 = [("7/6(화)", 3), ("7/7(수)", 3), ("7/8(목)", 3)];
    let d2 = [("7/6(화)", 3), ("7/7(수)", 3)];
    let two = week(
        &d2,
        &["문학", "확률과 통계", "일본어Ⅰ", "물리학Ⅰ"],
        &[("20101", &["문학", "확률과 통계", "일본어Ⅰ"]), ("20102", &["문학", "물리학Ⅰ"])],
        3,
        2,
    );
    let three = week(
        &d3,
        &["확률과 통계", "일본어Ⅰ", "화법과 작문"],
        &[("30101", &["확률과 통계", "일본어Ⅰ"]), ("30102", &["화법과 작문", "확률과 통계"])],
        3,
        2,
    );
    assert_eq!((grade_of(&two), grade_of(&three)), (Some(2), Some(3)));
    let mg = merge(&[two.clone(), three.clone()], &[String::from("일본어Ⅰ")]).unwrap();
    let m = &mg.model;
    let ids: Vec<&str> = m.exams.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, ["문학", "확률과 통계(2학년)", "일본어Ⅰ", "물리학Ⅰ", "확률과 통계(3학년)", "화법과 작문"]);
    assert_eq!(
        mg.renamed,
        [
            (0, String::from("확률과 통계"), String::from("확률과 통계(2학년)")),
            (1, String::from("확률과 통계"), String::from("확률과 통계(3학년)"))
        ]
    );
    assert!(mg.notes.is_empty(), "{:?}", mg.notes);
    assert_eq!(m.days.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["7/6(화)", "7/7(수)", "7/8(목)"]);
    assert_eq!(m.students.len(), 4);
    let sits = |id: &str| -> Vec<&str> {
        let st = m.students.iter().find(|s| s.id == id).unwrap();
        st.exams.iter().map(|&e| m.exams[e].id.as_str()).collect()
    };
    assert_eq!(sits("20101"), ["문학", "확률과 통계(2학년)", "일본어Ⅰ"]);
    assert_eq!(sits("30102"), ["화법과 작문", "확률과 통계(3학년)"]);
    // the shared paper puts a 2학년 and a 3학년 student in one exam: one period for both
    let (s, _) = run(m, &polls(500));
    let t = s.timetable.unwrap();
    let jp = ids.iter().position(|x| *x == "일본어Ⅰ").unwrap();
    assert_eq!(m.takers()[jp].len(), 2);
    assert!(check(m, &t).feasible());

    // without `shared`, 일본어Ⅰ is two papers too
    let apart = merge(&[two.clone(), three.clone()], &[]).unwrap();
    assert_eq!(apart.model.exams.len(), 7);
    assert_eq!(apart.renamed.len(), 4);

    // two files of one grade: their papers are one; a student in both sits both lists
    let more_two = week(&d2, &["확률과 통계", "기하"], &[("20101", &["기하"]), ("20201", &["확률과 통계"])], 3, 2);
    let same = merge(&[two.clone(), more_two.clone()], &[]).unwrap();
    assert!(same.renamed.is_empty());
    let sm = &same.model;
    assert_eq!(
        sm.exams.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
        ["문학", "확률과 통계", "일본어Ⅰ", "물리학Ⅰ", "기하"]
    );
    let st = sm.students.iter().find(|s| s.id == "20101").unwrap();
    assert_eq!(
        st.exams.iter().map(|&e| sm.exams[e].id.as_str()).collect::<Vec<_>>(),
        ["문학", "확률과 통계", "일본어Ⅰ", "기하"]
    );
    assert_eq!(sm.students.len(), 3);
    assert!(same.notes.iter().any(|n| n.contains("1명")), "{:?}", same.notes);

    // a week whose 학번s do not tell its grade: named by its place
    let named = week(&d2, &["확률과 통계"], &[("김하늘", &["확률과 통계"])], 3, 2);
    assert_eq!(grade_of(&named), None);
    let by_place = merge(&[two.clone(), named], &[]).unwrap();
    assert!(by_place.model.exams.iter().any(|e| e.id == "확률과 통계(2번째)"), "{:?}", by_place.model.exams);

    // fixed periods stay; one paper fixed twice must agree
    let mut fixed_two = two.clone();
    fixed_two.exams[0].day = Some(0);
    fixed_two.exams[0].period = Some(1);
    let f = merge(&[fixed_two.clone(), three.clone()], &[]).unwrap();
    assert_eq!((f.model.exams[0].day, f.model.exams[0].period), (Some(0), Some(1)));
    let mut other = more_two.clone();
    other.exams.push(Exam { id: String::from("문학"), day: Some(1), period: None });
    let e = merge(&[fixed_two, other], &[]).unwrap_err();
    assert!(e.contains("문학") && e.contains("다른 날"), "{e}");

    // refused: other days, one 학번 under two names, nothing to merge
    let other_days = week(&[("7/7(수)", 3)], &["기하"], &[("20301", &["기하"])], 3, 2);
    let e = merge(&[two.clone(), other_days], &[]).unwrap_err();
    assert!(e.contains("2번째 고사 주간의 시험 날"), "{e}");
    let mut renamed_student = more_two.clone();
    renamed_student.students[0].name = String::from("다른 이름");
    let e = merge(&[two.clone(), renamed_student], &[]).unwrap_err();
    assert!(e.contains("20101") && e.contains("두 이름"), "{e}");
    assert!(merge(&[], &[]).is_err());
    // the limits are the first week's, and it says so when they differ
    let mut loose = three.clone();
    loose.max_per_day = 2;
    let l = merge(&[two.clone(), loose], &[]).unwrap();
    assert_eq!(l.model.max_per_day, 3);
    assert!(l.notes.iter().any(|n| n.contains("하루 최대")), "{:?}", l.notes);
    // one week merges to itself
    let alone = merge(std::slice::from_ref(&three), &[]).unwrap();
    assert_eq!(alone.model, three);
    assert!(alone.renamed.is_empty());
}

/// Random grades merged: each week's students sit the same papers in the merged week (by
/// the names it gives), one paper per name and grade unless shared, and a timetable of the
/// merged week, read back for each week by those names, keeps every week's rules.
#[test]
fn random_grades_merged_keep_their_rules() {
    let mut rng = Rng::new(0x003E_46E5);
    let mut pick = |n: usize| rng.below(n as u64) as usize;
    let mut solved = 0;
    for round in 0..60 {
        let k = 2 + pick(3);
        let days: Vec<(String, u32)> = (0..3).map(|d| (format!("{}일", d + 1), 3)).collect();
        let mut weeks = Vec::new();
        for w in 0..k {
            let grade = if round % 5 == 0 { 2 } else { 1 + w as u32 };
            let n_days = 2 + pick(2);
            let exams: Vec<String> = (0..4 + pick(3)).map(|e| format!("과목{}", pick(8) * 10 + e % 2)).collect();
            let mut exams_unique: Vec<String> = Vec::new();
            for e in exams {
                if !exams_unique.contains(&e) {
                    exams_unique.push(e);
                }
            }
            let students: Vec<Taker> = (0..6 + pick(6))
                .map(|s| {
                    let mut mine: Vec<usize> = Vec::new();
                    for e in 0..exams_unique.len() {
                        if pick(3) == 0 && mine.len() < 3 {
                            mine.push(e);
                        }
                    }
                    Taker { id: format!("{grade}{:02}{:02}", w + 1, s + 1), name: String::new(), exams: mine }
                })
                .collect();
            weeks.push(ExamModel {
                title: format!("주간 {w}"),
                days: days[..n_days].iter().map(|(n, p)| Day { name: n.clone(), periods: *p }).collect(),
                exams: exams_unique.into_iter().map(|id| Exam { id, day: None, period: None }).collect(),
                students,
                max_per_day: 3,
                easy_per_day: 2,
            });
        }
        let shared: Vec<String> = if round % 3 == 0 { vec![String::from("과목10")] } else { Vec::new() };
        let mg = merge(&weeks, &shared).unwrap();
        let m = &mg.model;
        let name_in = |w: usize, id: &str| -> String {
            mg.renamed.iter().find(|r| r.0 == w && r.1 == id).map_or(id.to_string(), |r| r.2.clone())
        };
        for (w, wk) in weeks.iter().enumerate() {
            for st in &wk.students {
                let mine = m.students.iter().find(|x| x.id == st.id).unwrap();
                for &e in &st.exams {
                    let n = name_in(w, &wk.exams[e].id);
                    assert!(mine.exams.iter().any(|&x| m.exams[x].id == n), "{} sits {n}", st.id);
                }
            }
        }
        // the papers: one per (name, grade) unless shared
        let mut papers: Vec<(String, Option<u32>)> = Vec::new();
        for wk in &weeks {
            let g = grade_of(wk);
            for x in &wk.exams {
                let key = (x.id.clone(), if shared.contains(&x.id) { None } else { g });
                if !papers.contains(&key) {
                    papers.push(key);
                }
            }
        }
        assert_eq!(m.exams.len(), papers.len(), "round {round}");
        let (s, _) = run(m, &polls(300));
        let Some(t) = s.timetable else { continue };
        solved += 1;
        for (w, wk) in weeks.iter().enumerate() {
            let back = Timetable {
                at: wk
                    .exams
                    .iter()
                    .map(|x| {
                        let n = name_in(w, &x.id);
                        t.at[m.exams.iter().position(|y| y.id == n).unwrap()]
                    })
                    .collect(),
            };
            // the week's own days may be fewer: its rules over the merged days
            let own = ExamModel { days: m.days.clone(), ..wk.clone() };
            let r = check(&own, &back);
            assert!(r.feasible(), "round {round}, week {w}: {:?}", r.messages(&own));
        }
    }
    assert!(solved >= 40, "only {solved} merged weeks solved");
    println!(
        "exam: 60 random merges of 2 to 4 grades, every student's papers by the merged names, {solved} solved and read back for each grade"
    );
}

#[test]
fn a_grade_of_common_exams_and_weeks_shaped_again() {
    // 1학년: 4 classes of 30, every student sits the same six exams.
    let students: Vec<(String, String)> =
        (1..=4).flat_map(|c| (1..=30).map(move |n| (format!("1{c:02}{n:02}"), format!("학생{c}-{n}")))).collect();
    let common: Vec<String> =
        ["공통국어1", "공통수학1", "공통영어1", "한국사1", "통합사회1", "통합과학1"].map(String::from).to_vec();
    let o = ExamDraft { common: common.clone(), ..ExamDraft::default() };
    let first = roster_week(&students, &o).unwrap();
    assert_eq!(first.title, "1학년 고사");
    assert_eq!(grade_of(&first), Some(1));
    assert_eq!(first.exams.iter().map(|x| x.id.clone()).collect::<Vec<_>>(), common);
    assert_eq!(first.days.len(), 3, "six exams at two a day");
    assert!(first.students.iter().all(|s| s.exams == (0..6).collect::<Vec<_>>()));
    assert_eq!(first.students[31].name, "학생2-2");
    let (s, _) = run(&first, &polls(2_000));
    assert_eq!((s.status, s.cost), (Status::Optimal, Some(0)));
    // Without common exams: the students and no exams yet; shaped with them, the same week.
    let bare = roster_week(&students, &ExamDraft::default()).unwrap();
    assert!(bare.exams.is_empty() && bare.students.len() == 120);
    assert_eq!(reshape(&bare, &o).unwrap(), first);

    // A grade's week drafted once and shaped again is the week drafted with those settings.
    let p = project_for(&kids(41, 150, 4), 5, 6);
    let base = draft(&p, None, &ExamDraft::default()).unwrap();
    let names: Vec<String> = base.exams.iter().map(|x| x.id.clone()).collect();
    for o in [
        ExamDraft::default(),
        ExamDraft {
            skip: vec![names[0].clone(), String::from("없는 과목")],
            common: vec![String::from("문학"), names[1].clone()],
            day_count: 4,
            periods: Some(4),
            ..ExamDraft::default()
        },
        ExamDraft {
            days: ["월", "화", "수", "목", "금"].map(String::from).to_vec(),
            max_per_day: Some(2),
            easy_per_day: Some(1),
            title: Some(String::from("기말")),
            ..ExamDraft::default()
        },
        // a skipped course that is also everyone's: one exam for all, after the others
        ExamDraft { skip: vec![names[2].clone()], common: vec![names[2].clone()], ..ExamDraft::default() },
    ] {
        assert_eq!(reshape(&base, &o).unwrap(), draft(&p, None, &o).unwrap(), "{o:?}");
    }
    // Fixed days and periods stay where the new days have them.
    let mut fixed = first.clone();
    fixed.exams[0].day = Some(2);
    fixed.exams[0].period = Some(3);
    fixed.exams[1].period = Some(3);
    let kept = reshape(&fixed, &ExamDraft { day_count: 3, ..ExamDraft::default() }).unwrap();
    assert_eq!((kept.exams[0].day, kept.exams[0].period, kept.exams[1].period), (Some(2), Some(3), Some(3)));
    let short = reshape(&fixed, &ExamDraft { day_count: 2, periods: Some(2), ..ExamDraft::default() }).unwrap();
    assert_eq!((short.exams[0].day, short.exams[0].period, short.exams[1].period), (None, None, None));

    // With the 2학년 week (its own days, more than 1학년's): one school week, the grades'
    // exams sharing periods.
    let second = base;
    assert!(second.days.len() > first.days.len());
    let mg = merge(&[second.clone(), first.clone()], &[]).unwrap();
    assert!(mg.renamed.is_empty(), "no exam of one name in both grades");
    assert_eq!(mg.model.students.len(), 270);
    assert_eq!(mg.model.exams.len(), second.exams.len() + 6);
    let (s, _) = run(&mg.model, &polls(5_000));
    let t = s.timetable.unwrap();
    assert!(check(&mg.model, &t).feasible());
    let shared_periods = mg
        .model
        .slots()
        .iter()
        .filter(|&&x| {
            (0..second.exams.len()).any(|e| t.at[e] == Some(x))
                && (second.exams.len()..mg.model.exams.len()).any(|e| t.at[e] == Some(x))
        })
        .count();
    println!(
        "exam: 1학년 120 (6 common exams) with 2학년 150 ({} exams) in {} days of 3: {:?}, {} over two a day, {} periods with both grades",
        second.exams.len(),
        second.days.len(),
        s.status,
        s.cost.unwrap(),
        shared_periods
    );
    assert!(shared_periods > 0);
}
