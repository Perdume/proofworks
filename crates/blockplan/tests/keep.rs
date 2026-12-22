//! 수강 정정 뒤 다시 짜기: the earlier plan kept where the changes do not reach.

mod common;

use blockmodel::Plan;
use blockplan::keep::{Earlier, Fate, earlier, free_sections, make_room, solve_keeping};
use blockplan::solve::{SolveOptions, solve};
use common::*;

fn polls(n: u64) -> SolveOptions {
    SolveOptions { seconds: 600.0, polls: Some(n), start: None }
}

fn plan_of(m: &blockmodel::Model, o: &SolveOptions) -> Plan {
    let mut now = || 0.0;
    solve(m, o, &mut now, &mut |_, _| {}).unwrap().plan.unwrap()
}

/// The earlier choices of `e` that `plan` puts in another block or leaves out.
fn moved(m: &blockmodel::Model, e: &Earlier, plan: &Plan) -> usize {
    let mut at: Vec<Vec<Option<usize>>> = m.students.iter().map(|st| vec![None; st.courses.len()]).collect();
    for sec in &plan.sections {
        for &s in &sec.students {
            let i = m.students[s].courses.iter().position(|&c| c == sec.course).unwrap();
            at[s][i] = Some(sec.block);
        }
    }
    e.at.iter()
        .zip(&at)
        .flat_map(|(was, now)| was.iter().zip(now))
        .filter(|(was, now)| was.is_some_and(|k| **now != Some(e.sections[k].block)))
        .count()
}

#[test]
fn keeps_what_the_changes_do_not_reach() {
    let kids0 = kids(5, 240, 5);
    let p0 = project_for(&kids0, 6, 10);
    let plan0 = plan_of(&p0.model, &polls(20_000));
    let v = plan0.to_value(&p0.model);

    // Nothing changed: every choice stays in its section.
    let e = earlier(&p0.model, &v);
    assert_eq!(e.placed(), 240 * 5 - plan0.dropped.len());
    let mut now = || 0.0;
    let k = solve_keeping(&p0.model, &e, &polls(20_000), &mut now, &mut |_, _| {}).unwrap();
    assert_eq!(k.cmp.counts, [e.placed(), 0, 0, 0], "{:?}", &k.cmp.changes[..k.cmp.changes.len().min(5)]);
    assert!(k.cmp.changes.is_empty() && k.cmp.placed == 0 && k.cmp.renamed.is_empty());

    // 수강신청 정정: 12 leave, 12 come, 8 change a choice.
    let mut kids1: Vec<Kid> = kids0[12..].to_vec();
    let mut more = kids(77, 12, 5);
    for (i, k) in more.iter_mut().enumerate() {
        k.class = 9;
        k.number = i as u32 + 1;
    }
    kids1.extend(more);
    for k in kids1.iter_mut().skip(20).step_by(25).take(8) {
        let new = COURSES.iter().map(|c| c.0).find(|c| !k.courses.contains(c)).unwrap();
        k.courses[0] = new;
    }
    let p1 = project_for(&kids1, 6, 10);
    let e = earlier(&p1.model, &v);
    let fresh = plan_of(&p1.model, &polls(20_000));
    let mut now = || 0.0;
    let k = solve_keeping(&p1.model, &e, &polls(20_000), &mut now, &mut |_, _| {}).unwrap();
    let plan = k.solved.plan.as_ref().unwrap();
    let report = k.solved.report.as_ref().unwrap();
    assert!(report.feasible());
    assert!(report.cost <= fresh.dropped.len() as u64, "{} left out, afresh {}", report.cost, fresh.dropped.len());
    let afresh = moved(&p1.model, &e, &fresh);
    let kept = moved(&p1.model, &e, plan);
    let [same, section, block, left] = k.cmp.counts;
    assert_eq!(block + left, kept);
    assert_eq!(same + section + block + left, e.placed());
    assert_eq!(k.cmp.changes.len(), section + block + left + k.cmp.placed);
    assert!(k.cmp.changes.iter().all(|c| c.fate != Fate::Same));
    println!(
        "정정 (12 out, 12 in, 8 changed): afresh {afresh} of {} earlier choices in another block; kept: {same} same section, {section} other section, {block} other block, {left} left out, {} placed new",
        e.placed(),
        k.cmp.placed
    );
    assert!(kept * 10 < afresh, "kept {kept}, afresh {afresh}");
}

/// Changes of `k` that move an earlier choice (another section, another block, left out).
fn moves(k: &blockplan::keep::Kept) -> usize {
    k.cmp.counts[1] + k.cmp.counts[2] + k.cmp.counts[3]
}

#[test]
fn sections_stay_when_fewer_chose() {
    let kids0 = kids(5, 240, 5);
    let p0 = project_for(&kids0, 6, 10);
    let plan0 = plan_of(&p0.model, &polls(20_000));
    let v = plan0.to_value(&p0.model);
    // 정정: 40 students leave; some courses now need fewer sections than they have.
    let p1 = project_for(&kids0[40..], 6, 10);
    let e = earlier(&p1.model, &v);
    let (free, free_block) = free_sections(&blockplan::project::to_value(&p1));
    let mut roomy = p1.model.clone();
    let raised = make_room(&mut roomy, &e, &free, &free_block);
    assert!(!raised.is_empty());
    for &(c, was) in &raised {
        assert!(roomy.courses[c].max_sections > was);
    }
    let mut now = || 0.0;
    let tight = solve_keeping(&p1.model, &e, &polls(4_000), &mut now, &mut |_, _| {}).unwrap();
    let kept = solve_keeping(&roomy, &e, &polls(4_000), &mut now, &mut |_, _| {}).unwrap();
    let (rt, rk) = (tight.solved.report.as_ref().unwrap(), kept.solved.report.as_ref().unwrap());
    assert!(rt.feasible() && rk.feasible());
    println!(
        "40 leave: {} courses may keep their sections; moves {} (left out {}) with the fewest sections, {} (left out {}) keeping them",
        raised.len(),
        moves(&tight),
        rt.cost,
        moves(&kept),
        rk.cost
    );
    assert!(rk.cost <= rt.cost);
    assert!(moves(&kept) < moves(&tight));
}

#[test]
fn teachers_keep_their_blocks() {
    let kids0 = kids(9, 180, 4);
    let p0 = project_for(&kids0, 5, 10);
    let mut v0 = blockplan::project::to_value(&p0);
    // two teachers for each course, three sections each at most
    let mut ts = Vec::new();
    for (c, course) in p0.model.courses.iter().enumerate() {
        for t in ["가", "나"] {
            ts.push(format!("{{\"id\":\"{}{t}\",\"courses\":[\"{}\"],\"max\":3}}", c + 1, course.id));
        }
    }
    let teachers = blockmodel::json::parse(&format!("[{}]", ts.join(","))).unwrap();
    let with_teachers = |v: &mut blockmodel::json::Value| {
        if let blockmodel::json::Value::Obj(f) = v {
            f.retain(|(k, _)| k != "teachers");
            f.push((String::from("teachers"), teachers.clone()));
        }
    };
    with_teachers(&mut v0);
    let p0 = blockplan::project::parse(&blockmodel::json::to_string(&v0)).unwrap();
    let plan0 = plan_of(&p0.model, &polls(20_000));
    assert!(blockmodel::check(&p0.model, &plan0).unwrap().feasible());
    assert!(plan0.sections.iter().all(|s| s.teacher.is_some()));
    let v = plan0.to_value(&p0.model);
    // 정정: 6 leave, 6 come
    let mut kids1: Vec<Kid> = kids0[6..].to_vec();
    let mut more = kids(31, 6, 4);
    for (i, k) in more.iter_mut().enumerate() {
        k.class = 9;
        k.number = i as u32 + 1;
    }
    kids1.extend(more);
    let mut v1 = blockplan::project::to_value(&project_for(&kids1, 5, 10));
    with_teachers(&mut v1);
    let p1 = blockplan::project::parse(&blockmodel::json::to_string(&v1)).unwrap();
    let e = earlier(&p1.model, &v);
    assert!(e.sections.iter().all(|x| x.teacher.is_some()));
    let mut now = || 0.0;
    let k = solve_keeping(&p1.model, &e, &polls(20_000), &mut now, &mut |_, _| {}).unwrap();
    let plan = k.solved.plan.as_ref().unwrap();
    assert!(k.solved.report.as_ref().unwrap().feasible());
    let m = &p1.model;
    let taught = |t: &str, c: usize, b: usize| {
        plan.sections
            .iter()
            .any(|s| s.course == c && s.block == b && s.teacher.map(|i| m.teachers[i].id.as_str()) == Some(t))
    };
    let kept_teachers = e.sections.iter().filter(|x| taught(x.teacher.as_deref().unwrap(), x.course, x.block)).count();
    let fresh = plan_of(&p1.model, &polls(20_000));
    let fresh_teachers = e
        .sections
        .iter()
        .filter(|x| {
            fresh.sections.iter().any(|s| {
                s.course == x.course
                    && s.block == x.block
                    && s.teacher.map(|i| m.teachers[i].id.as_str()) == x.teacher.as_deref()
            })
        })
        .count();
    let other = k.other.as_ref().expect("a plan that leaves out fewer");
    println!(
        "teachers: {kept_teachers} of {} earlier sections keep their teacher in their block (afresh {fresh_teachers}); left out {} with {} moved (shown, stays {}), or {} with {} moved",
        e.sections.len(),
        k.solved.cost.unwrap(),
        moves(&k),
        k.stays,
        other.report.cost,
        blockplan::keep::moved(&other.cmp)
    );
    assert!(fresh_teachers * 2 < kept_teachers);
    assert!(k.stays && other.report.feasible() && other.report.cost < k.solved.cost.unwrap());
    assert!(moves(&k) * 10 < blockplan::keep::moved(&other.cmp));
    assert_eq!(other.cmp, blockplan::keep::compare(m, &e, &other.plan));
}

#[test]
fn special_rooms_named_after_the_plan() {
    // The plan was made without the labs; then the school says the four sciences share 2
    // labs. The earlier plan is mended to fit them (sections over the labs closed, their
    // students to place again), and solving keeps the rest.
    let kids0 = kids(5, 240, 5);
    let p0 = project_for(&kids0, 6, 10);
    let plan0 = plan_of(&p0.model, &polls(20_000));
    let v = plan0.to_value(&p0.model);
    let mut m = p0.model.clone();
    let mut science: Vec<usize> =
        ["물리학", "화학", "생명과학", "지구과학"].iter().map(|n| m.course_index(n).unwrap()).collect();
    science.sort_unstable();
    m.rules.push(blockmodel::Rule::Rooms { name: String::from("과학실"), courses: science.clone(), rooms: 2 });
    m.validate().unwrap();
    let per_block = |secs: &mut dyn Iterator<Item = (usize, usize)>| {
        let mut n = vec![0; m.blocks.len()];
        for (c, b) in secs {
            n[b] += usize::from(science.contains(&c));
        }
        n
    };
    let was = per_block(&mut plan0.sections.iter().map(|s| (s.course, s.block)));
    assert!(was.iter().any(|&k| k > 2), "the plan without labs fits them already: {was:?}");
    let e = earlier(&m, &v);
    let mended = per_block(&mut e.plan(&m).sections.iter().map(|s| (s.course, s.block)));
    assert!(mended.iter().all(|&k| k <= 2), "{mended:?}");
    let mut now = || 0.0;
    let k = solve_keeping(&m, &e, &polls(20_000), &mut now, &mut |_, _| {}).unwrap();
    let plan = k.solved.plan.as_ref().unwrap();
    assert!(k.solved.report.as_ref().unwrap().feasible());
    let now_per = per_block(&mut plan.sections.iter().map(|s| (s.course, s.block)));
    assert!(now_per.iter().all(|&k| k <= 2), "{now_per:?}");
    let afresh = moved(&m, &e, &plan_of(&m, &polls(20_000)));
    let kept = moved(&m, &e, plan);
    println!(
        "labs named after the plan: science sections per block {was:?} → mended {mended:?} → {now_per:?}; of {} earlier choices {kept} moved (afresh {afresh}), {} left out",
        e.placed(),
        k.solved.report.as_ref().unwrap().cost
    );
    assert!(kept < afresh, "kept {kept}, afresh {afresh}");
}

#[test]
fn part_time_teachers_after_the_plan() {
    // The plan is out; then a teacher can no longer come on the day of a block they teach
    // in: another teacher of the course takes the section. When none of the course's
    // teachers can come then, its sections there close and their students go elsewhere;
    // few other choices move.
    let kids0 = kids(9, 180, 4);
    let p0 = project_for(&kids0, 5, 10);
    let mut v0 = blockplan::project::to_value(&p0);
    let mut ts = Vec::new();
    for (c, course) in p0.model.courses.iter().enumerate() {
        for t in ["가", "나"] {
            ts.push(format!("{{\"id\":\"{}{t}\",\"courses\":[\"{}\"],\"max\":3}}", c + 1, course.id));
        }
    }
    if let blockmodel::json::Value::Obj(f) = &mut v0 {
        f.retain(|(k, _)| k != "teachers");
        f.push((String::from("teachers"), blockmodel::json::parse(&format!("[{}]", ts.join(","))).unwrap()));
    }
    let p0 = blockplan::project::parse(&blockmodel::json::to_string(&v0)).unwrap();
    let plan0 = plan_of(&p0.model, &polls(20_000));
    let v = plan0.to_value(&p0.model);
    let first = &plan0.sections[0];
    let (c, b, t) = (first.course, first.block, first.teacher.unwrap());
    let there: usize = plan0.sections.iter().filter(|s| s.course == c && s.block == b).map(|s| s.students.len()).sum();
    for gone in [vec![t], p0.model.qualified()[c].clone()] {
        let mut m = p0.model.clone();
        for &x in &gone {
            m.teachers[x].blocks.retain(|&y| y != b);
        }
        let e = earlier(&m, &v);
        let mut now = || 0.0;
        let k = solve_keeping(&m, &e, &polls(20_000), &mut now, &mut |_, _| {}).unwrap();
        let plan = k.solved.plan.as_ref().unwrap();
        assert!(k.solved.report.as_ref().unwrap().feasible());
        assert!(!plan.sections.iter().any(|s| s.teacher.is_some_and(|x| gone.contains(&x)) && s.block == b));
        let fresh = plan_of(&m, &polls(20_000));
        let afresh = moved(&m, &e, &fresh);
        println!(
            "part-time: {} no longer in {} ({there} students of {} there); kept plan moves {} of {} earlier choices, left out {} (afresh moves {afresh})",
            gone.iter().map(|&x| m.teachers[x].id.as_str()).collect::<Vec<_>>().join(", "),
            m.blocks[b].id,
            m.courses[c].id,
            moves(&k),
            e.placed(),
            k.solved.cost.unwrap()
        );
        if gone.len() == 1 {
            assert_eq!(moves(&k), 0);
        } else {
            assert!(!plan.sections.iter().any(|s| s.course == c && s.block == b));
            assert!(moves(&k) * 10 < afresh);
        }
    }
}
