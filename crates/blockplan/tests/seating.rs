//! 고사실 배정: random small weeks against every seating there is, both ways of seating (the
//! bound never claims too much and says exactly when no seating exists; the search finds the
//! fewest proctors and then the fewest pairs), the reasons word for word, a small week whose
//! answers are worked out by hand, a made-up school of three grades whose electives leave
//! some students without an exam in a period, and JSON round trips.

mod common;

use std::collections::BTreeSet;
use std::time::Instant;

use blockmodel::json::{self, Value};
use blockplan::exam::{Day, Exam, ExamModel, Slot, Taker, Timetable};
use blockplan::seating::{
    Mode, Room, Rules, SeatModel, SeatOptions, SeatSolved, Seating, Setup, bound, check, classrooms, fixed_seating,
    room_class, solve,
};
use blockplan::solve::Status;
use common::*;

fn polls(n: u64) -> SeatOptions {
    SeatOptions { seconds: 600.0, polls: Some(n) }
}

/// Solve, checking the answer and every cost told along the way.
fn run(m: &ExamModel, sm: &SeatModel, o: &SeatOptions) -> SeatSolved {
    let t0 = Instant::now();
    let mut now = || t0.elapsed().as_secs_f64() * 1000.0;
    let mut seen = Vec::new();
    let s = solve(m, sm, o, &mut now, &mut |c| seen.push(c));
    if let Some(x) = &s.seating {
        let r = check(m, sm, x);
        assert!(r.ok(), "{:?}", r.problems);
        assert_eq!(Some(r.cost), s.cost);
        assert_eq!(s.report.as_ref(), Some(&r));
        assert!(s.bound.cost <= r.cost);
        assert_eq!(s.status == Status::Optimal, r.cost == s.bound.cost);
        assert_eq!(seen.first().copied(), s.start, "the start is told first");
        assert!(seen.windows(2).all(|w| w[0] > w[1]), "each cost told is lower: {seen:?}");
        assert_eq!(seen.last().copied(), s.cost, "the last cost told is the answer's");
    } else {
        assert!(seen.is_empty());
    }
    s
}

/// Advance `idx` (digits below `base`) to the next; false after the last.
fn next(idx: &mut [usize], base: usize) -> bool {
    for d in idx.iter_mut() {
        *d += 1;
        if *d < base {
            return true;
        }
        *d = 0;
    }
    false
}

/// One room for the week: every way to put the students who need a seat into rooms that
/// keeps the rules; `f` gets the rooms (per student) of each.
fn every_fixed(sm: &SeatModel, mut f: impl FnMut(&[Option<usize>])) {
    let n = sm.class.len();
    let who: Vec<usize> = (0..n).filter(|&s| sm.needs_seat(s)).collect();
    let nr = sm.setup.rooms.len();
    if nr == 0 {
        if who.is_empty() {
            f(&vec![None; n]);
        }
        return;
    }
    let mut idx = vec![0usize; who.len()];
    loop {
        let mut room = vec![None; n];
        let mut count = vec![0u32; nr];
        let mut ok = true;
        for (k, &s) in who.iter().enumerate() {
            room[s] = Some(idx[k]);
            count[idx[k]] += 1;
            ok &= sm.allowed(s, idx[k]);
        }
        if ok && (0..nr).all(|r| count[r] <= sm.setup.rooms[r].seats) {
            f(&room);
        }
        if !next(&mut idx, nr) {
            return;
        }
    }
}

/// The best way found for one period: (proctors, pairs) and each (student, room).
type Way = ((u64, usize), Vec<(usize, usize)>);

/// Room by period, period `i` alone, counted here without the checker: the fewest
/// (proctors, (exam, room) pairs) over every way to put the students present into rooms
/// that keeps the rules, with the (student, room) of one such way; none when no way does.
fn best_period(sm: &SeatModel, i: usize) -> Option<Way> {
    let who: Vec<usize> = (0..sm.class.len()).filter(|&s| sm.present[s].iter().any(|x| x.0 == i)).collect();
    let nr = sm.setup.rooms.len();
    if who.is_empty() {
        return Some(((0, 0), Vec::new()));
    }
    if nr == 0 {
        return None;
    }
    let mut best: Option<Way> = None;
    let mut idx = vec![0usize; who.len()];
    loop {
        let (mut count, mut sit) = (vec![0usize; nr], vec![0usize; nr]);
        let mut pairs = BTreeSet::new();
        let mut ok = true;
        for (k, &s) in who.iter().enumerate() {
            let r = idx[k];
            count[r] += 1;
            ok &= sm.allowed(s, r);
            if let Some(e) = sm.exam_at(s, i) {
                sit[r] += 1;
                pairs.insert((e, r));
            }
        }
        if ok && (0..nr).all(|r| count[r] as u64 <= u64::from(sm.setup.rooms[r].seats)) {
            let cost: u64 = (0..nr).map(|r| u64::from(sm.staff(sit[r], count[r]))).sum();
            let v = (cost, pairs.len());
            if best.as_ref().is_none_or(|b| v < b.0) {
                best = Some((v, who.iter().copied().zip(idx.iter().copied()).collect()));
            }
        }
        if !next(&mut idx, nr) {
            return best;
        }
    }
}

fn random_week(rng: &mut Rng) -> (ExamModel, Timetable, Setup) {
    let nd = 1 + rng.below(2) as usize;
    let days: Vec<Day> =
        (0..nd).map(|d| Day { name: format!("{}일", d + 1), periods: 1 + rng.below(3) as u32 }).collect();
    let ne = 1 + rng.below(5) as usize;
    let exams: Vec<Exam> = (0..ne).map(|e| Exam { id: format!("과목{e}"), day: None, period: None }).collect();
    let slots: Vec<Slot> =
        days.iter().enumerate().flat_map(|(d, x)| (1..=x.periods).map(move |p| Slot { day: d, period: p })).collect();
    let at: Vec<Option<Slot>> =
        (0..ne).map(|_| (rng.below(8) != 0).then(|| slots[rng.below(slots.len() as u64) as usize])).collect();
    let ns = 1 + rng.below(7) as usize;
    let students = (0..ns)
        .map(|s| {
            // two grades of two classes, and now and then a 학번 without a class
            let id = if rng.below(10) == 0 {
                format!("전학{s}")
            } else {
                format!("{}{:02}{:02}", 1 + rng.below(2), 1 + rng.below(2), s + 1)
            };
            let mut exams = Vec::new();
            for e in 0..ne {
                // no two exams in one period: the timetable is a valid one for the student
                if rng.below(2) == 0 && !exams.iter().any(|&o: &usize| at[o].is_some() && at[o] == at[e]) {
                    exams.push(e);
                }
            }
            Taker { id, name: String::new(), exams }
        })
        .collect();
    let m = ExamModel { title: String::from("무작위"), days, exams, students, max_per_day: 3, easy_per_day: 3 };
    let names = ["1-1", "1-2", "2-1", "2-2", "강당"];
    let nr = rng.below(4) as usize;
    let rooms: Vec<Room> = (0..nr)
        .map(|k| Room { name: names[(k + rng.below(2) as usize * 2) % 5].to_string(), seats: 1 + rng.below(5) as u32 })
        .fold(Vec::new(), |mut v: Vec<Room>, r| {
            if !v.iter().any(|o| o.name == r.name) {
                v.push(r);
            }
            v
        });
    let rules = Rules {
        mode: if rng.below(2) == 0 { Mode::Fixed } else { Mode::Move },
        own_room: rng.below(4) == 0,
        study: rng.below(3) != 0,
        exam_staff: rng.below(3) as u32 + 1,
        study_staff: rng.below(3) as u32,
    };
    (m, Timetable { at }, Setup { rooms, rules })
}

#[test]
fn random_weeks_against_every_seating() {
    let mut rng = Rng::new(5);
    // per mode: cases, without a seating, the bound met, more pairs than the fewest
    let mut stats = [[0usize; 4]; 2];
    let n = 3000;
    for i in 0..n {
        let (m, t, setup) = random_week(&mut rng);
        let sm = SeatModel::new(&m, &t, &setup);
        let b = bound(&m, &sm);
        // (proctors, pairs) of the best seating, and the fewest pairs there could be
        let (best, groups): (Option<(u64, usize)>, usize) = match setup.rules.mode {
            Mode::Fixed => {
                let mut best: Option<(u64, usize)> = None;
                every_fixed(&sm, |room| {
                    let x = fixed_seating(&m, &sm, room);
                    let r = check(&m, &sm, &x);
                    assert!(r.ok(), "case {i}: {:?}", r.problems);
                    assert!(b.cost <= r.cost, "case {i}: the bound {} beats a seating of {}", b.cost, r.cost);
                    let v = (r.cost, r.spread);
                    if best.is_none_or(|o| v < o) {
                        best = Some(v);
                    }
                });
                let classes: BTreeSet<_> =
                    (0..m.students.len()).filter(|&s| sm.needs_seat(s)).filter_map(|s| sm.class[s]).collect();
                (best, classes.len())
            }
            Mode::Move => {
                let mut place: Vec<Vec<(usize, u32)>> = vec![Vec::new(); m.students.len()];
                let mut total = Some((0u64, 0usize));
                for (k, need) in b.periods.iter().enumerate() {
                    match best_period(&sm, k) {
                        None => total = None,
                        Some(((cost, pairs), rooms)) => {
                            assert!(need.staff <= cost, "case {i}: period {k} bound {} beats {cost}", need.staff);
                            total = total.map(|x| (x.0 + cost, x.1 + pairs));
                            let mut seat = vec![0u32; sm.setup.rooms.len()];
                            for (s, r) in rooms {
                                seat[r] += 1;
                                place[s].push((r, seat[r]));
                            }
                        }
                    }
                }
                if let Some(v) = total {
                    // the checker counts as this test does
                    let r = check(&m, &sm, &Seating { place });
                    assert!(r.ok(), "case {i}: {:?}", r.problems);
                    assert_eq!((r.cost, r.spread), v, "case {i}");
                }
                let sat: BTreeSet<_> = sm.sits.iter().flatten().collect();
                (total, sat.len())
            }
        };
        let st = &mut stats[usize::from(setup.rules.mode == Mode::Move)];
        st[0] += 1;
        // the bound says no exactly when nothing keeps the rules
        assert_eq!(b.short.is_empty(), best.is_some(), "case {i}: {:?}", b.short);
        let s = run(&m, &sm, &polls(20));
        match best {
            None => {
                st[1] += 1;
                assert_eq!(s.status, Status::NoPlan);
                assert!(s.seating.is_none());
            }
            Some((cost, spread)) => {
                let r = s.report.as_ref().unwrap();
                assert_eq!((r.cost, r.spread), (cost, spread), "case {i}: {setup:?} {:?}", m.students);
                st[2] += usize::from(cost == b.cost);
                st[3] += usize::from(spread > groups);
            }
        }
        // a seating and its setup survive JSON
        if let Some(x) = &s.seating {
            let v = json::parse(&json::to_string(&x.to_value(&m, &sm))).unwrap();
            let (setup2, x2) = Seating::from_value(&m, &t, &v).unwrap();
            assert_eq!((&setup2, &x2), (&setup, x), "case {i}");
        }
    }
    for (mode, st) in [Mode::Fixed, Mode::Move].iter().zip(stats) {
        println!(
            "seating: {} random weeks {} against every seating: {} with none, the bound met in {} of the rest, {} with more pairs than groups",
            st[0],
            mode.word(),
            st[1],
            st[2],
            st[3]
        );
        assert!(st[1] > 30 && st[2] > 300 && st[3] > 10, "{st:?}");
    }
}

#[test]
fn room_names() {
    assert_eq!(room_class("2-3"), Some((2, 3)));
    assert_eq!(room_class("2-03"), Some((2, 3)));
    assert_eq!(room_class(" 1 - 10 "), Some((1, 10)));
    assert_eq!(room_class("2학년 3반"), Some((2, 3)));
    assert_eq!(room_class("2학년3반"), Some((2, 3)));
    for x in ["시청각실", "203", "2-", "-3", "12-1", "2-100", "0-1", "2-0", "2-3a", "2반"] {
        assert_eq!(room_class(x), None, "{x}");
    }
}

/// A week of one day from the exams' periods and (학번, name, exams).
fn week(periods: u32, at: &[(&str, u32)], students: &[(&str, &str, &[&str])]) -> (ExamModel, Timetable) {
    let pos = |x: &str| at.iter().position(|y| y.0 == x).unwrap();
    let m = ExamModel {
        title: String::from("시험"),
        days: vec![Day { name: String::from("7/6(월)"), periods }],
        exams: at.iter().map(|x| Exam { id: x.0.to_string(), day: None, period: None }).collect(),
        students: students
            .iter()
            .map(|(id, name, ex)| Taker {
                id: id.to_string(),
                name: name.to_string(),
                exams: ex.iter().map(|e| pos(e)).collect(),
            })
            .collect(),
        max_per_day: 3,
        easy_per_day: 3,
    };
    let t = Timetable { at: at.iter().map(|x| Some(Slot { day: 0, period: x.1 })).collect() };
    (m, t)
}

fn rooms(list: &[(&str, u32)]) -> Vec<Room> {
    list.iter().map(|x| Room { name: x.0.to_string(), seats: x.1 }).collect()
}

/// 가람 and 나래 of 1-1 sit 국어 first, 가람 and 다솜 of 1-2 수학 next; 라온 sits none.
fn four() -> (ExamModel, Timetable) {
    week(
        2,
        &[("국어", 1), ("수학", 2)],
        &[
            ("10101", "가람", &["국어", "수학"]),
            ("10102", "나래", &["국어"]),
            ("10201", "다솜", &["수학"]),
            ("10202", "라온", &[]),
        ],
    )
}

#[test]
fn reasons_word_for_word() {
    let (m, t) = four();
    let setup = |list: &[(&str, u32)], rules: Rules| Setup { rooms: rooms(list), rules };
    let fixed = Rules::default();
    let moving = Rules { mode: Mode::Move, ..Rules::default() };
    let short = |s: &Setup| bound(&m, &SeatModel::new(&m, &t, s)).short;
    assert_eq!(short(&setup(&[], fixed)), ["고사실이 없어요"]);
    assert_eq!(short(&setup(&[("1-1", 2)], fixed)), ["앉을 학생은 3명인데 좌석은 2개예요"]);
    assert_eq!(
        short(&setup(&[("1-1", 2), ("강당", 1)], fixed)),
        ["1-1반 학생 2명이 앉을 좌석이 자기 반 교실을 빼면 1개뿐이에요"]
    );
    assert!(short(&setup(&[("1-1", 2), ("강당", 1)], Rules { own_room: true, ..fixed })).is_empty());
    // room by period, everyone present while the grade sits: the same in both periods
    assert_eq!(
        short(&setup(&[("1-1", 2), ("강당", 1)], moving)),
        [
            "7/6(월) 1교시: 1-1반 학생 2명이 앉을 좌석이 자기 반 교실을 빼면 1개뿐이에요",
            "7/6(월) 2교시: 1-1반 학생 2명이 앉을 좌석이 자기 반 교실을 빼면 1개뿐이에요"
        ]
    );
    // elsewhere when they sit none: only 가람 and 나래 in the first period
    assert_eq!(
        short(&setup(&[("1-1", 2), ("강당", 1)], Rules { study: false, ..moving })),
        ["7/6(월) 1교시: 1-1반 학생 2명이 앉을 좌석이 자기 반 교실을 빼면 1개뿐이에요"]
    );
    assert_eq!(
        short(&setup(&[("강당", 1)], Rules { study: false, ..moving })),
        ["7/6(월) 1교시: 앉을 학생은 2명인데 좌석은 1개예요", "7/6(월) 2교시: 앉을 학생은 2명인데 좌석은 1개예요"]
    );

    // The checker, one room for the week.
    let sm = SeatModel::new(&m, &t, &setup(&[("1-1", 2), ("1-2", 2), ("시청각실", 1)], fixed));
    assert_eq!(sm.present[1], [(0, true), (1, false)], "나래 studies while 수학 is sat");
    assert!(sm.present[3].is_empty(), "라온 sits nothing, so is elsewhere");
    let problems = |sm: &SeatModel, place: Vec<Vec<(usize, u32)>>| check(&m, sm, &Seating { place }).problems;
    assert_eq!(
        problems(&sm, Vec::new()),
        ["학생이 4명인데 자리는 0명 것이에요", "고사실이 없는 학생 3명: 10101 가람, 10102 나래, 10201 다솜"]
    );
    let good = vec![vec![(1, 1); 2], vec![(1, 2); 2], vec![(0, 1); 2], vec![]];
    let r = check(&m, &sm, &Seating { place: good.clone() });
    assert!(r.ok(), "{:?}", r.problems);
    // 1-2 holds sitters in both periods (2 + 2), 1-1 다솜 studying then sitting (1 + 2)
    assert_eq!((r.cost, r.spread, r.staff.clone(), r.counts.clone()), (7, 2, vec![3, 4], vec![1, 2, 0]));
    let uses: Vec<_> = r.uses[0].iter().map(|u| (u.slot, u.exams.clone(), u.study, u.staff)).collect();
    assert_eq!(uses, [(0, vec![], 1, 1), (1, vec![(1, 1)], 0, 2)]);
    let with = |k: usize, p: Vec<(usize, u32)>| {
        let mut x = good.clone();
        x[k] = p;
        x
    };
    assert_eq!(
        problems(&sm, with(0, vec![(0, 1); 2])),
        [
            "자기 반 교실에서 시험 보는 학생 1명: 10101 가람",
            "1-1 고사실 1번 좌석에 2명이 앉아요: 10101 가람, 10201 다솜"
        ]
    );
    assert_eq!(problems(&sm, with(1, vec![(1, 2)])), ["시험·자습 교시 가운데 자리가 빠진 학생 1명: 10102 나래"]);
    assert_eq!(problems(&sm, with(2, vec![(0, 1), (2, 1)])), ["고사실 고정인데 자리가 바뀌는 학생 1명: 10201 다솜"]);
    assert_eq!(problems(&sm, with(1, vec![(1, 3); 2])), ["1-2 고사실의 좌석 번호는 1부터 2까지인데 3번이 있어요"]);
    let both = |a: Vec<(usize, u32)>, b: Vec<(usize, u32)>| {
        let mut x = good.clone();
        x[1] = a;
        x[2] = b;
        x
    };
    assert_eq!(
        problems(&sm, both(vec![(2, 1); 2], vec![(2, 2); 2])),
        ["시청각실 고사실의 좌석 번호는 1부터 1까지인데 2번이 있어요", "시청각실 고사실에 2명인데 좌석은 1개예요"]
    );
    assert_eq!(problems(&sm, with(1, vec![(1, 1); 2])), ["1-2 고사실 1번 좌석에 2명이 앉아요: 10101 가람, 10102 나래"]);

    // Room by period: the seats of a room in each period.
    let sm = SeatModel::new(&m, &t, &setup(&[("1-1", 2), ("1-2", 2), ("시청각실", 1)], moving));
    let r = check(&m, &sm, &Seating { place: good.clone() });
    assert!(r.ok(), "{:?}", r.problems);
    // (exam, room) pairs: 국어 in 1-2, 수학 in 1-2 and in 1-1
    assert_eq!((r.cost, r.spread), (7, 3));
    assert_eq!(
        problems(&sm, both(vec![(2, 1), (1, 2)], vec![(2, 2), (0, 1)])),
        [
            "시청각실 고사실 7/6(월) 1교시: 2명인데 좌석은 1개예요",
            "시청각실 고사실의 좌석 번호는 1부터 1까지인데 2번이 있어요"
        ]
    );
    assert_eq!(
        problems(&sm, with(1, vec![(1, 1), (1, 2)])),
        ["1-2 고사실 1번 좌석에 2명이 앉아요: 10101 가람, 10102 나래"]
    );
    // a student may change rooms and seats from period to period
    assert!(check(&m, &sm, &Seating { place: with(2, vec![(2, 1), (0, 1)]) }).ok());
}

#[test]
fn small_week_both_ways() {
    // Kept out of their own classrooms, 가람 (1-1) and 다솜 (1-2) can share only 시청각실, of
    // one seat, so 수학 needs two rooms, and the bound knows: 7 proctors either way. With
    // own classrooms allowed, room by period needs 6; the room for the week still 7, as 나래
    // sits with 가람 first and studies next.
    let (m, t) = four();
    let list = rooms(&[("1-1", 2), ("1-2", 2), ("시청각실", 1)]);
    for (mode, own_room, cost, bound, status) in [
        (Mode::Fixed, false, 7, 7, Status::Optimal),
        (Mode::Move, false, 7, 7, Status::Optimal),
        (Mode::Fixed, true, 7, 6, Status::Best),
        (Mode::Move, true, 6, 6, Status::Optimal),
    ] {
        let setup = Setup { rooms: list.clone(), rules: Rules { mode, own_room, ..Rules::default() } };
        let sm = SeatModel::new(&m, &t, &setup);
        let s = run(&m, &sm, &polls(50));
        assert_eq!((s.cost, s.bound.cost, s.status), (Some(cost), bound, status), "{mode:?} {own_room}");
        let need: Vec<_> = s.bound.periods.iter().map(|p| (p.exam_rooms, p.rooms, p.staff)).collect();
        let second = if own_room { (1, 2, 3) } else { (2, 2, 4) };
        assert_eq!(need, [(1, 2, 3), second], "{mode:?} {own_room}");
    }
}

/// A school of three grades, `classes` classes of `size` each, two exam days of three
/// periods. Grade 1 sits six exams everyone takes; grade 2 two of those, one of three
/// electives (A), one of four (B), and 기하 or 확률과 통계 for three in five (C); grade 3
/// one of two (D), one of two (F), and one of four 과학Ⅱ-type electives for half (E), on the
/// first day only. A class leans to the first or the second half of each list.
fn school(classes: u32, size: u32, seed: u64) -> (ExamModel, Timetable) {
    let mut rng = Rng::new(seed);
    let names = [
        "국어",
        "수학",
        "영어",
        "통합사회",
        "통합과학",
        "한국사", // grade 1
        "문학",
        "영어Ⅰ",
        "물리학Ⅰ",
        "경제",
        "생활과 윤리",
        "화학Ⅰ",
        "한국지리",
        "정치와 법",
        "지구과학Ⅰ",
        "기하",
        "확률과 통계", // grade 2
        "화법과 작문",
        "언어와 매체",
        "미적분",
        "경제 수학",
        "물리학Ⅱ",
        "화학Ⅱ",
        "생명과학Ⅱ",
        "사회문제 탐구", // grade 3
    ];
    let pos = |x: &str| names.iter().position(|y| *y == x).unwrap();
    let slot = |d: usize, p: u32| Some(Slot { day: d, period: p });
    let mut at = vec![None; names.len()];
    for (x, s) in [
        ("국어", slot(0, 1)),
        ("수학", slot(0, 2)),
        ("영어", slot(0, 3)),
        ("통합사회", slot(1, 1)),
        ("통합과학", slot(1, 2)),
        ("한국사", slot(1, 3)),
        ("문학", slot(0, 1)),
        ("영어Ⅰ", slot(1, 1)),
        ("기하", slot(0, 3)),
        ("확률과 통계", slot(0, 3)),
        ("화법과 작문", slot(0, 1)),
        ("언어와 매체", slot(0, 1)),
        ("미적분", slot(0, 2)),
        ("경제 수학", slot(0, 2)),
    ] {
        at[pos(x)] = s;
    }
    for x in ["물리학Ⅰ", "경제", "생활과 윤리"] {
        at[pos(x)] = slot(0, 2);
    }
    for x in ["화학Ⅰ", "한국지리", "정치와 법", "지구과학Ⅰ"] {
        at[pos(x)] = slot(1, 2);
    }
    for x in ["물리학Ⅱ", "화학Ⅱ", "생명과학Ⅱ", "사회문제 탐구"] {
        at[pos(x)] = slot(0, 3);
    }
    let mut students = Vec::new();
    for g in 1..=3u32 {
        for c in 1..=classes {
            let lean = rng.below(2) as usize;
            for k in 1..=size {
                // the class's half of the list three times in four
                let pick = |rng: &mut Rng, list: &[&str]| -> usize {
                    let half = list.len().div_ceil(2);
                    let i = if rng.below(4) != 0 {
                        lean * half + rng.below((list.len() - lean * half).min(half) as u64) as usize
                    } else {
                        rng.below(list.len() as u64) as usize
                    };
                    pos(list[i])
                };
                let mut mine: Vec<usize> = Vec::new();
                match g {
                    1 => mine.extend(0..6),
                    2 => {
                        mine.extend([pos("문학"), pos("영어Ⅰ")]);
                        mine.push(pick(&mut rng, &["물리학Ⅰ", "경제", "생활과 윤리"]));
                        mine.push(pick(&mut rng, &["화학Ⅰ", "지구과학Ⅰ", "한국지리", "정치와 법"]));
                        if rng.below(5) < 3 {
                            mine.push(pick(&mut rng, &["기하", "확률과 통계"]));
                        }
                    }
                    _ => {
                        mine.push(pick(&mut rng, &["화법과 작문", "언어와 매체"]));
                        mine.push(pick(&mut rng, &["미적분", "경제 수학"]));
                        if rng.below(2) == 0 {
                            mine.push(pick(&mut rng, &["물리학Ⅱ", "화학Ⅱ", "생명과학Ⅱ", "사회문제 탐구"]));
                        }
                    }
                }
                students.push(Taker { id: format!("{g}{c:02}{k:02}"), name: String::new(), exams: mine });
            }
        }
    }
    let m = ExamModel {
        title: String::from("세 학년 학교"),
        days: vec![
            Day { name: String::from("7/6(화)"), periods: 3 },
            Day { name: String::from("7/7(수)"), periods: 3 },
        ],
        exams: names.iter().map(|x| Exam { id: x.to_string(), day: None, period: None }).collect(),
        students,
        max_per_day: 3,
        easy_per_day: 3,
    };
    (m, Timetable { at })
}

#[test]
fn school_of_three_grades() {
    let (m, t) = school(10, 28, 3);
    let budget = std::env::var("SEAT_POLLS").ok().and_then(|x| x.parse().ok()).unwrap_or(3_000);
    for (mode, study) in [(Mode::Fixed, true), (Mode::Move, true), (Mode::Fixed, false), (Mode::Move, false)] {
        let setup = Setup { rooms: classrooms(&m, None), rules: Rules { mode, study, ..Rules::default() } };
        assert_eq!(setup.rooms.len(), 30);
        let sm = SeatModel::new(&m, &t, &setup);
        let s = run(&m, &sm, &polls(budget));
        let r = s.report.as_ref().unwrap();
        println!(
            "seating: school of 3 grades x 10 classes x 28 in their 30 classrooms, {}, {}: {} proctors (bound {}, greedy start {}), {} pairs, {} moves, {:.0} ms",
            mode.word(),
            if study { "자습 in a room" } else { "elsewhere without an exam" },
            r.cost,
            s.bound.cost,
            s.start.unwrap(),
            r.spread,
            s.moves,
            s.elapsed_ms
        );
        // a seating and its setup survive JSON
        let x = s.seating.as_ref().unwrap();
        let (setup2, x2) = Seating::parse(&m, &t, &json::to_string(&x.to_value(&m, &sm))).unwrap();
        assert_eq!((&setup2, &x2), (&setup, x));
    }
}

/// Grade 2 alone: `classes` classes of 30, each student in 5 of 20 electives (some more
/// popular than others), one exam a period over four days of five periods, so that in each
/// period a fifth of the grade or so sits and the rest study.
fn scattered_school(classes: u32, seed: u64) -> (ExamModel, Timetable) {
    let mut rng = Rng::new(seed);
    let weight: Vec<u64> = (0..20).map(|e| 1 + (e % 5)).collect();
    let mut students = Vec::new();
    for c in 1..=classes {
        for k in 1..=30u32 {
            let mut mine: Vec<usize> = Vec::new();
            while mine.len() < 5 {
                let mut r = rng.below(weight.iter().sum());
                let mut e = 0;
                while r >= weight[e] {
                    r -= weight[e];
                    e += 1;
                }
                if !mine.contains(&e) {
                    mine.push(e);
                }
            }
            students.push(Taker { id: format!("2{c:02}{k:02}"), name: String::new(), exams: mine });
        }
    }
    let m = ExamModel {
        title: String::from("선택과목이 흩어진 학년"),
        days: (1..=4).map(|d| Day { name: format!("{d}일차"), periods: 5 }).collect(),
        exams: (0..20).map(|e| Exam { id: format!("선택{}", e + 1), day: None, period: None }).collect(),
        students,
        max_per_day: 5,
        easy_per_day: 5,
    };
    let t = Timetable { at: (0..20).map(|e| Some(Slot { day: e / 5, period: e as u32 % 5 + 1 })).collect() };
    (m, t)
}

#[test]
fn room_by_period_when_electives_scatter() {
    // With one room for the week nearly every room holds a sitter of nearly every exam, so
    // it needs two proctors nearly every period; room by period, each period's sitters
    // fill as few rooms as they can and the others study in the rest.
    let (m, t) = scattered_school(8, 7);
    let budget = std::env::var("SEAT_POLLS").ok().and_then(|x| x.parse().ok()).unwrap_or(1_000);
    for study in [true, false] {
        let mut cost = Vec::new();
        for mode in [Mode::Fixed, Mode::Move] {
            let setup = Setup { rooms: classrooms(&m, None), rules: Rules { mode, study, ..Rules::default() } };
            let sm = SeatModel::new(&m, &t, &setup);
            let s = run(&m, &sm, &polls(budget));
            let r = s.report.as_ref().unwrap();
            println!(
                "seating: grade of 8 classes x 30, 5 of 20 electives, one exam a period, {}, {}: {} proctors (bound {}, greedy start {}), {} pairs, {:.0} ms",
                mode.word(),
                if study { "자습 in a room" } else { "elsewhere without an exam" },
                r.cost,
                s.bound.cost,
                s.start.unwrap(),
                r.spread,
                s.elapsed_ms
            );
            if mode == Mode::Move {
                assert_eq!(s.status, Status::Optimal);
            }
            cost.push(r.cost);
        }
        assert!(cost[1] * 4 <= cost[0] * 3, "room by period saves a quarter or more: {cost:?}");
    }
}

#[test]
fn ops_json() {
    use blockplan::ops::{exam_rooms_check_op, exam_rooms_op};
    let (m, t) = four();
    let exam = json::to_string(&m.to_value());
    let tt = json::to_string(&json::obj([("exams", t.to_value(&m))]));
    let t0 = Instant::now();
    let rooms = r#""rooms":"1-1 2\n1-2, 2석\n시청각실 1""#;
    let solve = |opts: String| -> Result<Value, String> {
        let mut told = Vec::new();
        let out = exam_rooms_op(&exam, &opts, &mut || t0.elapsed().as_secs_f64() * 1000.0, &mut |p| {
            told.push(p.to_string())
        })?;
        let j = json::parse(&out).unwrap();
        // the first cost told is the start
        let first = told.first().map(|p| json::parse(p).unwrap());
        let start = j.get("start").filter(|v| **v != Value::Null);
        assert_eq!(first.as_ref().and_then(|v| v.get("cost")), start, "{told:?}");
        Ok(j)
    };
    let j = solve(format!(r#"{{"timetable":{tt},{rooms},"polls":50}}"#)).unwrap();
    let at = |v: &Value, path: &[&str]| path.iter().try_fold(v, |v, k| v.get(k)).cloned();
    assert_eq!(at(&j, &["status"]), Some(json::s("optimal")));
    assert_eq!(at(&j, &["words"]), Some(json::s("감독이 가장 적게 드는 배치예요 (더 줄일 수 없음을 확인했어요)")));
    assert_eq!((at(&j, &["cost"]), at(&j, &["lower_bound"])), (Some(Value::Int(7)), Some(Value::Int(7))));
    assert_eq!(at(&j, &["result", "report", "ok"]), Some(Value::Bool(true)));
    let Some(Value::Arr(periods)) = at(&j, &["result", "periods"]) else { panic!("{j:?}") };
    let staff: Vec<_> = periods.iter().map(|p| (at(p, &["staff"]), at(p, &["bound"]))).collect();
    assert_eq!(staff, [(Some(Value::Int(3)), Some(Value::Int(3))), (Some(Value::Int(4)), Some(Value::Int(4)))]);
    // The seating it gives, with its timetable, checks the same.
    let Some(Value::Obj(mut seat)) = at(&j, &["result", "seating"]) else { panic!("{j:?}") };
    seat.push((String::from("timetable"), json::parse(&tt).unwrap()));
    let c = json::parse(&exam_rooms_check_op(&exam, &json::to_string(&Value::Obj(seat.clone()))).unwrap()).unwrap();
    assert_eq!(at(&c, &["result", "report", "cost"]), Some(Value::Int(7)));
    assert_eq!(at(&c, &["result", "report", "ok"]), Some(Value::Bool(true)));
    // 가람 moved into 1-1, their own classroom: one problem, word for word.
    let Some(Value::Arr(list)) = seat.iter().find(|f| f.0 == "students").map(|f| f.1.clone()) else { panic!() };
    let moved: Vec<Value> = list
        .into_iter()
        .map(|x| {
            if x.get("id") == Some(&json::s("10101")) {
                json::obj([("id", json::s("10101")), ("room", json::s("1-1")), ("seat", Value::Int(2))])
            } else {
                x
            }
        })
        .collect();
    for f in seat.iter_mut() {
        if f.0 == "students" {
            f.1 = Value::Arr(moved.clone());
        }
    }
    let c = json::parse(&exam_rooms_check_op(&exam, &json::to_string(&Value::Obj(seat))).unwrap()).unwrap();
    let Some(Value::Arr(problems)) = at(&c, &["result", "report", "problems"]) else { panic!("{c:?}") };
    assert_eq!(problems, [json::s("자기 반 교실에서 시험 보는 학생 1명: 10101 가람")]);
    // Room by period with own classrooms allowed: 6.
    let j =
        solve(format!(r#"{{"timetable":{tt},{rooms},"mode":"교시마다 이동","own_room":true,"polls":50}}"#)).unwrap();
    assert_eq!((at(&j, &["mode"]), at(&j, &["cost"])), (Some(json::s("move")), Some(Value::Int(6))));
    // Too few seats: no seating, why, before solving.
    let j = solve(format!(r#"{{"timetable":{tt},"rooms":"강당 2","polls":50}}"#)).unwrap();
    assert_eq!(at(&j, &["status"]), Some(json::s("noplan")));
    assert_eq!(at(&j, &["bound", "short"]), Some(Value::Arr(vec![json::s("앉을 학생은 3명인데 좌석은 2개예요")])));
    assert_eq!(at(&j, &["result"]), None);
    // Refusals word for word.
    let clash = r#"{"exams":[{"exam":"국어","day":"7/6(월)","period":1},{"exam":"수학","day":"7/6(월)","period":1}]}"#;
    for (opts, want) in [
        (String::from(r#"{"rooms":"강당 9"}"#), "고사 시간표(timetable)가 없어요"),
        (
            format!(r#"{{"timetable":{clash}}}"#),
            "시간표에서 10101 가람이 국어와 수학을 같은 교시(7/6(월) 1교시)에 봐요 (시간표를 먼저 고쳐 주세요)",
        ),
        (format!(r#"{{"timetable":{tt},"mode":"sideways"}}"#), "mode는 fixed나 move여야 하는데 'sideways'이에요"),
        (format!(r#"{{"timetable":{tt},"rooms":"강당 9\n강당 3"}}"#), "고사실 '강당'이 두 번 나와요"),
        (format!(r#"{{"timetable":{tt},"rooms":"강당"}}"#), "1번째 줄: '강당' 고사실의 좌석 수가 없어요 (예: 강당 28)"),
        (format!(r#"{{"timetable":{tt},"rooms":"강당 0"}}"#), "1번째 줄: 좌석 수 0은(는) 1부터 1000까지여야 해요"),
        (String::from("{"), "고사실 배정 설정이 JSON이 아니에요 (1번째 바이트: expected a string key)"),
    ] {
        assert_eq!(solve(opts).unwrap_err(), want);
    }
}
