//! The operations the page and the CLI share, JSON in and out (the WebAssembly exports in
//! [`crate::wasm`] only move bytes).
//!
//! - [`import_op`]: a registration file → what was read, and a first project.
//! - [`group_blocks_op`]: a project and the registration's 선택군 → the project with its
//!   blocks after them.
//! - [`bound_op`]: a project → counts per course and the reasons choices must be left out.
//! - [`solve_op`]: a project → the plan, its check, and each left-out choice explained;
//!   with an earlier plan (수강 정정 뒤), the plan that keeps the most of it and what moved.
//! - [`check_op`]: a project and a plan (edited by hand) → the same report.
//! - [`compare_op`]: a project, a plan and an earlier plan → the report and what moved.
//! - [`whatif_op`]: a project and its plan → what one more section, one more student per
//!   section, one more classroom or a teacher for a section would buy, each with its plan.
//! - [`xlsx_op`]: a project and a plan → the workbook (with an earlier plan, its sheet of
//!   the students who moved).
//! - [`wcnf_op`]: a project → the MaxSAT instance in DIMACS WCNF.
//! - the exam timetable: [`exam_draft_op`], [`exam_roster_op`], [`exam_merge_op`],
//!   [`exam_bound_op`], [`exam_solve_op`], [`exam_check_op`], [`exam_xlsx_op`],
//!   [`exam_proctor_op`], [`exam_slips_op`] (each student's slip to print); and its rooms
//!   (고사실 배정): [`exam_rooms_op`], [`exam_rooms_check_op`], [`exam_seatmap_op`] (the
//!   seat charts to print).

use blockmodel::json::{self, Value};
use blockmodel::{Model, Plan, Report, check};

use crate::explain::{advice, explain};
use crate::export::labels;
use crate::import::{Group, Registration, import};
use crate::keep::{self, Comparison, Earlier};
use crate::project::{self, DraftOptions, GroupBlocks, Project};
use crate::solve::{SolveOptions, Solved, Status, solve};
use crate::table::{self, Table, col_letter};
use crate::whatif::{NO_BETTER, Trial, WhatIf, candidates, effect, what_if};

fn arr<T>(items: impl IntoIterator<Item = T>, f: impl Fn(T) -> Value) -> Value {
    Value::Arr(items.into_iter().map(f).collect())
}

fn num(v: Option<&Value>) -> Option<i64> {
    match v {
        Some(Value::Int(n)) => Some(*n),
        Some(Value::Str(s)) => s.trim().parse().ok(),
        _ => None,
    }
}

fn opt_u32(v: Option<&Value>) -> Option<u32> {
    num(v).and_then(|n| u32::try_from(n).ok())
}

/// Draft options from JSON (`{"blocks", "rooms", "max", "min", "title"}`; `"max": null`
/// or 0 for no limit).
pub fn draft_options(j: &Value) -> DraftOptions {
    let d = DraftOptions::default();
    DraftOptions {
        blocks: opt_u32(j.get("blocks")).filter(|&b| b > 0).map(|b| b as usize),
        rooms: opt_u32(j.get("rooms")).filter(|&r| r > 0),
        max: match j.get("max") {
            Some(Value::Null) => None,
            v => match opt_u32(v) {
                Some(0) => None,
                Some(x) => Some(x),
                None => d.max,
            },
        },
        min: opt_u32(j.get("min")).filter(|&x| x > 0).unwrap_or(d.min),
        title: match j.get("title") {
            Some(Value::Str(t)) => t.trim().to_string(),
            _ => d.title,
        },
    }
}

fn table_json(t: &Table, header: Option<usize>) -> Value {
    let from = header.unwrap_or(0);
    let preview = arr(t.rows.iter().skip(from).take(6), |r| arr(r.iter().take(30), |c| json::s(c)));
    json::obj([
        ("format", json::s(t.format)),
        ("sheet", json::s(&t.sheet)),
        ("encoding", json::s(t.encoding)),
        ("rows", json::int(t.rows.len())),
        ("preview", preview),
        ("warnings", arr(&t.warnings, |w| json::s(w))),
    ])
}

fn registration_json(r: &Registration) -> Value {
    let choices: usize = r.students.iter().map(|s| s.courses.len()).sum();
    let most = r.students.iter().map(|s| s.courses.len()).max().unwrap_or(0);
    json::obj([
        ("layout", json::s(r.layout.code())),
        ("layout_words", json::s(r.layout.words())),
        ("header_row", json::int(r.header + 1)),
        ("course_row", json::int(r.course_row + 1)),
        ("group_row", r.group_row.map_or(Value::Null, |g| json::int(g + 1))),
        ("id_columns", arr(&r.id_cols, |&c| json::s(&col_letter(c)))),
        ("name_column", r.name_col.map_or(Value::Null, |c| json::s(&col_letter(c)))),
        ("data_columns", arr(&r.data_cols, |&c| json::s(&col_letter(c)))),
        ("students", json::int(r.students.len())),
        ("choices", json::int(choices)),
        ("most_choices", json::int(most)),
        (
            "courses",
            arr(&r.courses, |c| {
                json::obj([
                    ("name", json::s(&c.name)),
                    ("count", json::int(c.count)),
                    ("variants", arr(&c.variants, |v| json::s(v))),
                ])
            }),
        ),
        (
            "groups",
            arr(&r.groups, |g| {
                json::obj([
                    ("name", json::s(&g.name)),
                    ("pick", g.pick.map_or(Value::Null, |(lo, hi)| arr([lo, hi], json::int))),
                    ("courses", arr(&g.courses, |c| json::s(c))),
                ])
            }),
        ),
        ("warnings", arr(&r.warnings, |w| json::s(w))),
    ])
}

/// The first row of a registration's header: its header row, or the row of 선택군 labels
/// over it.
fn head_from(r: &Registration) -> usize {
    r.group_row.map_or(r.header, |g| g.min(r.header))
}

/// `op_import`: read a registration file (bytes of .xlsx, .xls, CSV or pasted text) and
/// draft a project with options `{"blocks", "rooms", "max", "min", "title"}`, and
/// `"by_groups": true` for its blocks after the 선택군 ([`project::group_blocks`]; then
/// `group_blocks` says which blocks each got, else it is null).
pub fn import_op(bytes: &[u8], opts: &str) -> Result<String, String> {
    let t = table::read(bytes)?;
    if t.rows.is_empty() {
        return Err("표에 내용이 없어요".into());
    }
    let reg = import(&t.rows)?;
    let j = json::parse(opts).unwrap_or(Value::Null);
    let p = project::draft(&reg, &draft_options(&j))?;
    let (p, by_groups) = match j.get("by_groups") {
        Some(Value::Bool(true)) => {
            let (q, list) = project::group_blocks(&p, &reg.groups)?;
            (q, group_blocks_json(&list))
        }
        _ => (p, Value::Null),
    };
    Ok(json::to_string(&json::obj([
        ("table", table_json(&t, Some(head_from(&reg)))),
        ("registration", registration_json(&reg)),
        ("project", project::to_value(&p)),
        ("group_blocks", by_groups),
    ])))
}

fn group_blocks_json(list: &[GroupBlocks]) -> Value {
    arr(list, |g| {
        json::obj([
            ("name", json::s(&g.name)),
            ("blocks", arr(&g.blocks, |b| json::s(b))),
            ("courses", arr(&g.courses, |c| json::s(c))),
        ])
    })
}

/// `op_group_blocks`: the project with its blocks after the 선택군 (options
/// `{"groups": [{"name", "pick": [lo, hi] or null, "courses"}]}`, as `op_import` reports
/// them), and which blocks each got.
pub fn group_blocks_op(project_src: &str, opts: &str) -> Result<String, String> {
    let p = read_project(project_src)?;
    let j = json::parse(opts).map_err(|_| String::from("선택군 설정이 JSON이 아니에요"))?;
    let bad = || String::from("선택군(groups)은 이름(name)과 과목(courses)이 있는 목록이어야 해요");
    let Some(Value::Arr(list)) = j.get("groups") else { return Err(bad()) };
    let mut groups = Vec::new();
    for g in list {
        let (Some(Value::Str(name)), Some(Value::Arr(cs))) = (g.get("name"), g.get("courses")) else {
            return Err(bad());
        };
        let pick = match g.get("pick") {
            Some(Value::Arr(x)) if x.len() == 2 => match (opt_u32(x.first()), opt_u32(x.get(1))) {
                (Some(lo), Some(hi)) if 1 <= lo && lo <= hi => Some((lo, hi)),
                _ => return Err(bad()),
            },
            None | Some(Value::Null) => None,
            _ => return Err(bad()),
        };
        let courses = cs.iter().map(|c| if let Value::Str(c) = c { Ok(c.clone()) } else { Err(bad()) });
        groups.push(Group { name: name.clone(), pick, courses: courses.collect::<Result<_, _>>()? });
    }
    let (q, list) = project::group_blocks(&p, &groups)?;
    Ok(json::to_string(&json::obj([("project", project::to_value(&q)), ("groups", group_blocks_json(&list))])))
}

fn read_project(src: &str) -> Result<Project, String> {
    project::parse(src)
}

/// Counts per course and the hand-checkable reasons, as JSON.
fn overview(m: &Model) -> Result<Value, String> {
    let b = blockmodel::bound(m).map_err(|e| e.to_string())?;
    let chosen = m.chosen_counts();
    let choices: u32 = chosen.iter().sum();
    let most = m.students.iter().map(|s| s.courses.len()).max().unwrap_or(0);
    Ok(json::obj([
        ("students", json::int(m.students.len())),
        ("choices", json::int(choices)),
        ("most_choices", json::int(most)),
        ("blocks", json::int(m.blocks.len())),
        (
            "courses",
            arr(m.courses.iter().enumerate(), |(c, course)| {
                json::obj([
                    ("id", json::s(&course.id)),
                    ("chosen", json::int(chosen[c])),
                    ("min_sections", json::int(course.min_sections)),
                    ("max_sections", json::int(course.max_sections)),
                ])
            }),
        ),
        ("bound", json::obj([("drops", json::int(b.drops)), ("messages", arr(b.messages(m), |x| json::s(&x)))])),
    ]))
}

/// `op_bound`: counts and reasons before solving.
pub fn bound_op(project_src: &str) -> Result<String, String> {
    let p = read_project(project_src)?;
    Ok(json::to_string(&overview(&p.model)?))
}

fn report_json(r: &Report) -> Value {
    json::obj([
        ("cost", json::int(r.cost)),
        ("hard", json::int(r.hard)),
        ("feasible", Value::Bool(r.feasible())),
        (
            "violations",
            arr(&r.violations, |v| {
                json::obj([
                    ("kind", json::s(v.kind.as_str())),
                    ("hard", Value::Bool(v.hard)),
                    ("cost", json::int(v.cost)),
                    ("message", json::s(&v.message)),
                ])
            }),
        ),
    ])
}

/// The plan with everything the page shows about it: section labels, the check, each
/// left-out choice explained, and counts per course.
pub fn result_json(p: &Project, m: &Model, plan: &Plan, r: &Report) -> Value {
    let label = labels(m, plan);
    let name = |s: usize| p.names.get(s).map_or("", String::as_str);
    let whys = explain(m, plan);
    let dropped = arr(&whys, |w| {
        json::obj([
            ("student", json::s(&m.students[w.student].id)),
            ("name", json::s(name(w.student))),
            ("course", json::s(&m.courses[w.course].id)),
            ("reason", json::s(&w.reason)),
            ("advice", json::s(&advice(m, w))),
            ("fits", w.fits.map_or(Value::Null, |b| json::s(&m.blocks[b].id))),
            (
                "moves",
                arr(&w.moves, |mv| {
                    json::obj([
                        ("course", json::s(&m.courses[mv.course].id)),
                        ("from", json::s(&m.blocks[mv.from].id)),
                        ("to", json::s(&m.blocks[mv.to].id)),
                    ])
                }),
            ),
            ("free_blocks", arr(&w.free_blocks, |&b| json::s(&m.blocks[b].id))),
            (
                "instead",
                arr(&w.instead, |&(c, b, seats)| {
                    json::obj([
                        ("course", json::s(&m.courses[c].id)),
                        ("block", json::s(&m.blocks[b].id)),
                        ("seats", seats.map_or(Value::Null, json::int)),
                    ])
                }),
            ),
        ])
    });
    let chosen = m.chosen_counts();
    let courses = arr(m.courses.iter().enumerate(), |(c, course)| {
        let secs: Vec<usize> = (0..plan.sections.len()).filter(|&i| plan.sections[i].course == c).collect();
        let placed: usize = secs.iter().map(|&i| plan.sections[i].students.len()).sum();
        json::obj([
            ("id", json::s(&course.id)),
            ("chosen", json::int(chosen[c])),
            ("placed", json::int(placed)),
            ("dropped", json::int(plan.dropped.iter().filter(|d| d.1 == c).count())),
            ("sections", json::int(secs.len())),
        ])
    });
    json::obj([
        ("plan", plan.to_value(m)),
        ("labels", arr(&label, |l| json::s(l))),
        ("names", arr(&p.names, |n| json::s(n))),
        ("report", report_json(r)),
        ("dropped", dropped),
        ("courses", courses),
    ])
}

/// Solve options from JSON (`{"seconds", "polls", "start"}`), `start` being a plan of the
/// model `m` (one that does not read as such is ignored: the search starts afresh).
pub fn solve_options(j: &Value, m: &Model) -> SolveOptions {
    let d = SolveOptions::default();
    let seconds = match num(j.get("seconds")) {
        Some(s) if s > 0 => (s as f64).min(3600.0),
        _ => d.seconds,
    };
    let polls = num(j.get("polls")).and_then(|p| u64::try_from(p).ok()).filter(|&p| p > 0);
    let start = match j.get("start") {
        Some(p @ Value::Obj(_)) => Plan::from_json(&judged(m), &json::to_string(p)).ok(),
        _ => None,
    };
    SolveOptions { seconds, polls, start }
}

/// The report of a solve.
pub fn solved_json(p: &Project, s: &Solved) -> Value {
    let mut fields = vec![
        (String::from("status"), json::s(s.status.code())),
        (String::from("words"), json::s(s.status.words())),
        (String::from("cost"), s.cost.map_or(Value::Null, json::int)),
        (String::from("lower_bound"), json::int(s.lower_bound)),
        (
            String::from("bound"),
            json::obj([
                ("drops", json::int(s.bound.drops)),
                ("messages", arr(s.bound.messages(&s.model), |x| json::s(&x))),
            ]),
        ),
        (
            String::from("size"),
            json::obj([("vars", json::int(s.size.0)), ("hard", json::int(s.size.1)), ("soft", json::int(s.size.2))]),
        ),
        (String::from("elapsed_ms"), json::int(s.elapsed_ms.max(0.0) as u64)),
        (String::from("improvements"), json::int(s.improvements)),
        (String::from("steps"), json::int(s.steps)),
        (String::from("started"), s.started.map_or(Value::Null, json::int)),
    ];
    if let (Some(plan), Some(r)) = (&s.plan, &s.report) {
        fields.push((String::from("result"), result_json(p, &s.model, plan, r)));
    }
    Value::Obj(fields)
}

/// `op_solve` without the memory plumbing, options `{"seconds", "polls", "start", "keep"}`
/// (`start`: a plan to begin from, as `op_check` takes it). `progress` gets `{"cost",
/// "plan"}` of each better plan; the answer's `started` is the start plan's count of
/// left-out choices when the search began from it, else null.
///
/// `keep`: an earlier plan (수강 정정 뒤 다시 짜기, [`keep::solve_keeping`]): of the plan
/// that keeps the earlier places and the one that leaves out the fewest choices (and then
/// moves the fewest), the one to show first. The answer adds `keep` (the plan beside the
/// earlier one, as [`compare_op`] gives it), `raised` (courses that may keep the sections
/// they had, [`keep::make_room`]: `{"course", "sections", "needed"}`; a later check needs
/// them in the project), `stays` (whether the plan is the one that keeps the earlier
/// places) and `other` (the other plan when it leaves out fewer and moves more or the
/// other way round, `{"cost", "plan", "keep"}`, or null).
pub fn solve_op(
    project_src: &str,
    opts: &str,
    now: &mut dyn FnMut() -> f64,
    progress: &mut dyn FnMut(&str),
) -> Result<String, String> {
    let mut p = read_project(project_src)?;
    let j = json::parse(opts).unwrap_or(Value::Null);
    let kept = match j.get("keep") {
        Some(v @ Value::Obj(_)) => Some(keeping(&mut p, project_src, v)),
        _ => None,
    };
    let o = solve_options(&j, &p.model);
    let m = &p.model;
    let mut report = |cost: u64, plan: &Plan| {
        // A plan with drops comes from the relaxed model, whose students are the same.
        let v = json::obj([("cost", json::int(cost)), ("plan", plan.to_value(m))]);
        progress(&json::to_string(&v));
    };
    let Some((e, raised)) = kept else {
        let s = solve(m, &o, now, &mut report)?;
        return Ok(json::to_string(&solved_json(&p, &s)));
    };
    let k = keep::solve_keeping(m, &e, &o, now, &mut report)?;
    let mut v = solved_json(&p, &k.solved);
    if let (Value::Obj(f), Some(plan)) = (&mut v, &k.solved.plan) {
        let km = &k.solved.model;
        for (key, x) in f.iter_mut() {
            match key.as_str() {
                "words" if k.stays => *x = json::s(KEPT_WORDS),
                "started" => *x = Value::Null, // the mended earlier plan: `keep` says more
                _ => {}
            }
        }
        f.push((String::from("keep"), compared_json(&p, km, &e, plan, &k.cmp)));
        f.push((String::from("raised"), raised_json(m, &raised)));
        f.push((String::from("stays"), Value::Bool(k.stays)));
        let other = match &k.other {
            Some(s) => json::obj([
                ("cost", json::int(s.report.cost)),
                ("plan", s.plan.to_value(km)),
                ("keep", compared_json(&p, km, &e, &s.plan, &s.cmp)),
            ]),
            None => Value::Null,
        };
        f.push((String::from("other"), other));
    }
    Ok(json::to_string(&v))
}

/// The words of a plan that keeps the earlier places (in place of the search's).
pub const KEPT_WORDS: &str = "앞 편성의 자리를 가장 많이 지킨 편성이에요 (옮기는 학생이 가장 적어요)";

/// The earlier plan `v` read onto `p`, whose courses with no number of sections set in
/// `src` may keep as many as it had: the courses raised, with the most they had.
fn keeping(p: &mut Project, src: &str, v: &Value) -> (Earlier, Vec<(usize, u32)>) {
    let e = keep::earlier(&p.model, v);
    let (free, free_block) = keep::free_sections(&json::parse(src).unwrap_or(Value::Null));
    let raised = keep::make_room(&mut p.model, &e, &free, &free_block);
    (e, raised)
}

/// Courses given room to keep their sections, as JSON.
fn raised_json(m: &Model, raised: &[(usize, u32)]) -> Value {
    arr(raised, |&(c, was)| {
        json::obj([
            ("course", json::s(&m.courses[c].id)),
            ("sections", json::int(m.courses[c].max_sections)),
            ("needed", json::int(was)),
        ])
    })
}

/// A plan beside the earlier one, as JSON: counts by fate, and each changed choice with its
/// sections and blocks before and now.
fn compared_json(p: &Project, m: &Model, e: &Earlier, plan: &Plan, c: &Comparison) -> Value {
    let label = labels(m, plan);
    let name = |s: usize| p.names.get(s).map_or("", String::as_str);
    let before = |k: Option<usize>, f: &dyn Fn(usize) -> Value| k.map_or(Value::Null, f);
    let changes = arr(&c.changes, |x| {
        json::obj([
            ("student", json::s(&m.students[x.student].id)),
            ("name", json::s(name(x.student))),
            ("course", json::s(&m.courses[x.course].id)),
            ("fate", json::s(x.fate.code())),
            ("words", json::s(x.fate.words())),
            ("from", before(x.from, &|k| json::s(&e.sections[k].label))),
            ("from_block", before(x.from, &|k| json::s(&m.blocks[e.sections[k].block].id))),
            ("to", before(x.to, &|j| json::s(&label[j]))),
            ("to_block", before(x.to, &|j| json::s(&m.blocks[plan.sections[j].block].id))),
        ])
    });
    let renamed = arr(&c.renamed, |&(k, j)| {
        json::obj([
            ("course", json::s(&m.courses[plan.sections[j].course].id)),
            ("block", json::s(&m.blocks[plan.sections[j].block].id)),
            ("from", json::s(&e.sections[k].label)),
            ("to", json::s(&label[j])),
        ])
    });
    json::obj([
        ("earlier", json::int(e.placed())),
        ("same", json::int(c.counts[0])),
        ("section", json::int(c.counts[1])),
        ("block", json::int(c.counts[2])),
        ("left", json::int(c.counts[3])),
        ("placed", json::int(c.placed)),
        ("moved", json::int(keep::moved(c))),
        ("students", json::int(c.moved_students())),
        ("changes", changes),
        ("renamed", renamed),
    ])
}

/// The model a hand-edited plan is judged by: leaving out is allowed (the page lists what
/// is left out rather than refusing the plan).
fn judged(m: &Model) -> Model {
    let mut j = m.clone();
    j.allow_drop = true;
    j
}

/// `op_check` without the memory plumbing.
pub fn check_op(project_src: &str, plan_src: &str) -> Result<String, String> {
    let p = read_project(project_src)?;
    let m = judged(&p.model);
    let plan = Plan::from_json(&m, plan_src).map_err(|e| e.to_string())?;
    let r = check(&m, &plan).map_err(|e| e.to_string())?;
    Ok(json::to_string(&result_json(&p, &m, &plan, &r)))
}

/// `op_compare` without the memory plumbing, options `{"plan", "earlier"}`: the plan
/// checked as `op_check` does it (the project first given room as keeping gives it,
/// [`keep::make_room`]), with `keep` (the plan beside the earlier one: `earlier` choices
/// it placed, of those `same` section, another `section` in the block, another `block`,
/// `left` out; `placed` new; `moved` and the `students` they belong to; `changes`, each
/// `{"student", "name", "course", "fate", "words", "from", "from_block", "to",
/// "to_block"}`; `renamed` sections, `{"course", "block", "from", "to"}`) and `raised`.
pub fn compare_op(project_src: &str, opts: &str) -> Result<String, String> {
    let mut p = read_project(project_src)?;
    let j = json::parse(opts).unwrap_or(Value::Null);
    let (Some(pv @ Value::Obj(_)), Some(ev @ Value::Obj(_))) = (j.get("plan"), j.get("earlier")) else {
        return Err(String::from("견줄 편성(plan)과 앞 편성(earlier)이 있어야 해요"));
    };
    let (e, raised) = keeping(&mut p, project_src, ev);
    let m = judged(&p.model);
    let plan = Plan::from_json(&m, &json::to_string(pv)).map_err(|e| e.to_string())?;
    let r = check(&m, &plan).map_err(|e| e.to_string())?;
    let mut v = result_json(&p, &m, &plan, &r);
    if let Value::Obj(f) = &mut v {
        f.push((String::from("keep"), compared_json(&p, &m, &e, &plan, &keep::compare(&m, &e, &plan))));
        f.push((String::from("raised"), raised_json(&m, &raised)));
    }
    Ok(json::to_string(&v))
}

/// A change tried, as JSON: what it is, how the page makes it, the count of left-out choices
/// of its plan, and what it does there; with `w`, the gain over the unchanged settings and,
/// when there is one, the plan.
fn trial_json(t: &Trial, w: Option<&WhatIf>) -> Value {
    let mut f = vec![
        (String::from("kind"), json::s(t.change.code())),
        (String::from("words"), json::s(&t.change.words(&t.model))),
        (String::from("edit"), t.edit.to_value()),
        (String::from("status"), json::s(t.status.code())),
        (String::from("cost"), t.cost.map_or(Value::Null, json::int)),
        (String::from("used"), Value::Bool(t.used)),
        (String::from("effect"), json::s(&effect(t))),
    ];
    if let Some(w) = w {
        let gain = w.gain(t);
        if gain == 0 {
            f[6].1 = json::s(NO_BETTER);
        }
        f.push((String::from("gain"), json::int(gain)));
        let plan = match &t.plan {
            Some(p) if gain > 0 => p.to_value(&t.model),
            _ => Value::Null,
        };
        f.push((String::from("plan"), plan));
    }
    Value::Obj(f)
}

/// `op_whatif` without the memory plumbing: options `{"plan", "seconds", "polls", "limit"}`
/// (`plan`: the plan on screen, as `op_check` takes it; `seconds`: for all the searches
/// together, default 30; `polls`: each search's deterministic budget instead; `limit`: most
/// changes, default 8). `progress` gets `{"done", "of", "same", "trial"}` after each search
/// (`same`: the unchanged settings' best count so far; `trial`: null for their own search).
/// The answer: `before` (the plan on screen), `same` (`cost`, and the `plan` when searching
/// longer left out fewer), the `trials` that help most first with their `gain` and `plan`,
/// and `words`.
pub fn whatif_op(
    project_src: &str,
    opts: &str,
    now: &mut dyn FnMut() -> f64,
    progress: &mut dyn FnMut(&str),
) -> Result<String, String> {
    let p = read_project(project_src)?;
    let pv = json::parse(project_src).map_err(|e| e.msg.to_string())?;
    let j = json::parse(opts).unwrap_or(Value::Null);
    let m = &p.model;
    let plan = match j.get("plan") {
        Some(v @ Value::Obj(_)) => {
            Plan::from_json(&judged(m), &json::to_string(v)).map_err(|e| format!("편성을 읽지 못했어요: {e}"))?
        }
        _ => return Err(String::from("편성이 없어요. 먼저 편성을 짜 주세요")),
    };
    let limit = opt_u32(j.get("limit")).map_or(8, |x| x as usize).min(32);
    let changes = candidates(m, &plan, limit);
    let total = match num(j.get("seconds")) {
        Some(s) if s > 0 => (s as f64).min(3600.0),
        _ => 30.0,
    };
    let each = SolveOptions {
        seconds: (total / (changes.len() + 1) as f64).max(1.0),
        polls: num(j.get("polls")).and_then(|p| u64::try_from(p).ok()).filter(|&p| p > 0),
        start: None,
    };
    let w = what_if(&pv, m, &plan, &changes, &each, now, &mut |done, of, same, t| {
        let v = json::obj([
            ("done", json::int(done)),
            ("of", json::int(of)),
            ("same", json::int(same)),
            ("trial", t.map_or(Value::Null, |t| trial_json(t, None))),
        ]);
        progress(&json::to_string(&v));
    })?;
    let ranked = w.ranked();
    let words = match ranked.first() {
        _ if w.trials.is_empty() && w.before == 0 => String::from("조정이 필요한 선택이 없어요"),
        _ if w.trials.is_empty() => String::from(
            "바꿔 볼 것이 없어요: 조정이 걸린 과목의 반이 다 열리거나 차 있지 않고, 교실이나 맡을 교사가 모자란 곳도 없어요",
        ),
        Some(t) if w.gain(t) > 0 => format!(
            "가장 많이 줄이는 것: {} (조정 {}개 → {}개)",
            t.change.words(&t.model),
            w.same_cost,
            t.cost.unwrap_or(w.same_cost)
        ),
        _ => String::from("하나씩 바꿔서는 조정이 줄지 않았어요"),
    };
    let same_plan = if w.same_cost < w.before { w.same.to_value(m) } else { Value::Null };
    Ok(json::to_string(&json::obj([
        ("before", json::int(w.before)),
        ("same", json::obj([("cost", json::int(w.same_cost)), ("plan", same_plan)])),
        ("trials", arr(ranked, |t| trial_json(t, Some(&w)))),
        ("words", json::s(&words)),
    ])))
}

/// A file name from a title.
pub fn file_name(title: &str, ext: &str) -> String {
    let t = title.trim();
    let base = if t.is_empty() { "선택과목 블록 편성" } else { t };
    format!("{}.{ext}", base.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "_"))
}

/// `op_xlsx` without the memory plumbing: (JSON meta, workbook bytes). The plan JSON may
/// carry `"title"`, `"notes"` (lines for the last sheet) and `"earlier"` (the plan before
/// 수강 정정: a sheet of the choices that moved, the project given room as keeping gives
/// it).
pub fn xlsx_op(project_src: &str, plan_src: &str) -> Result<(String, Vec<u8>), String> {
    let mut p = read_project(project_src)?;
    let j = json::parse(plan_src).unwrap_or(Value::Null);
    let e = match j.get("earlier") {
        Some(v @ Value::Obj(_)) => Some(keeping(&mut p, project_src, v).0),
        _ => None,
    };
    p.model = judged(&p.model);
    let plan = Plan::from_json(&p.model, plan_src).map_err(|e| e.to_string())?;
    if let Some(Value::Str(t)) = j.get("title") {
        if !t.trim().is_empty() {
            p.title = t.trim().to_string();
        }
    }
    let notes: Vec<String> = match j.get("notes") {
        Some(Value::Arr(a)) => a
            .iter()
            .filter_map(|x| match x {
                Value::Str(s) => Some(s.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    let bytes = crate::export::xlsx(&p, &plan, &notes, e.as_ref());
    let filename = file_name(&p.title, "xlsx");
    Ok((json::to_string(&json::obj([("filename", json::s(&filename)), ("size", json::int(bytes.len()))])), bytes))
}

/// `op_wcnf` without the memory plumbing: the instance as DIMACS WCNF.
pub fn wcnf_op(project_src: &str) -> Result<(String, Vec<u8>), String> {
    let p = read_project(project_src)?;
    let (w, _) = blockmodel::encode(&p.model).map_err(|e| e.msg)?;
    let meta = json::obj([
        ("vars", json::int(w.num_vars)),
        ("hard", json::int(w.hard.len())),
        ("soft", json::int(w.soft.len())),
    ]);
    Ok((json::to_string(&meta), w.to_dimacs().into_bytes()))
}

/// An error as the JSON the page reads.
pub fn error_json(e: &str) -> String {
    json::to_string(&json::obj([("error", json::s(e))]))
}

// ---- exam timetables ------------------------------------------------------------------

fn strings(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Arr(a)) => a
            .iter()
            .filter_map(|x| match x {
                Value::Str(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Exam week options from JSON: `{"days": [names] or a count, "periods", "max_per_day",
/// "easy_per_day", "skip": [course names], "common": [exams everyone sits], "title"}`.
pub fn exam_draft_options(j: &Value) -> crate::exam::ExamDraft {
    let (days, day_count) = match j.get("days") {
        Some(Value::Arr(_)) => (strings(j.get("days")), 0),
        x => (Vec::new(), num(x).and_then(|n| usize::try_from(n).ok()).unwrap_or(0).min(crate::exam::MAX_DAYS)),
    };
    crate::exam::ExamDraft {
        days,
        day_count,
        periods: opt_u32(j.get("periods")).filter(|&p| p > 0),
        max_per_day: opt_u32(j.get("max_per_day")).filter(|&p| p > 0),
        easy_per_day: opt_u32(j.get("easy_per_day")),
        skip: strings(j.get("skip")),
        common: strings(j.get("common")),
        title: match j.get("title") {
            Some(Value::Str(t)) if !t.trim().is_empty() => Some(t.trim().to_string()),
            _ => None,
        },
    }
}

fn read_exam(src: &str) -> Result<crate::exam::ExamModel, String> {
    crate::exam::ExamModel::parse(src)
}

/// Exams with their takers, and the reasons before solving.
fn exam_overview(m: &crate::exam::ExamModel) -> Value {
    let b = crate::exam::bound(m);
    let takers = m.takers();
    json::obj([
        ("students", json::int(m.students.len())),
        ("slots", json::int(m.slots().len())),
        ("most_exams", json::int(m.students.iter().map(|s| s.exams.len()).max().unwrap_or(0))),
        (
            "exams",
            arr(m.exams.iter().enumerate(), |(e, x)| {
                json::obj([("id", json::s(&x.id)), ("takers", json::int(takers[e].len()))])
            }),
        ),
        (
            "bound",
            json::obj([
                ("none", Value::Bool(b.none)),
                ("cost", json::int(b.cost)),
                ("clique", arr(&b.clique, |&e| json::s(&m.exams[e].id))),
                ("messages", arr(b.messages(m), |x| json::s(&x))),
            ]),
        ),
    ])
}

/// `op_exam_draft`: a project (input) and `{"plan": plan or null, ...}` (the options of
/// [`exam_draft_options`]) → `{"exam": the exam week, ...counts and reasons}`. With a plan,
/// each student sits the exams of the sections they are in; without, of their choices.
///
/// With `"grades": [{"week", "common", "skip"}, ...]` (other grades' weeks, as exam-draft or
/// exam-roster made them) the week is the whole school's: each grade's week made again with
/// these days, periods and limits and its own `common` and `skip`
/// ([`crate::exam::reshape`]), then all merged after this one ([`crate::exam::merge`], with
/// `"shared"`), titled `"title"` or after the grades ([`crate::exam::school_title`]:
/// `1·2·3학년 고사`), and the answer has `renamed` and `notes` as op_exam_merge's (weeks
/// counted from 1, this one first).
pub fn exam_draft_op(project_src: &str, opts: &str) -> Result<String, String> {
    let p = read_project(project_src)?;
    let j = json::parse(opts).unwrap_or(Value::Null);
    let plan = match j.get("plan") {
        Some(x @ Value::Obj(_)) => {
            Some(Plan::from_json(&judged(&p.model), &json::to_string(x)).map_err(|e| e.to_string())?)
        }
        _ => None,
    };
    let o = exam_draft_options(&j);
    let m = crate::exam::draft(&p, plan.as_ref(), &o)?;
    let grades: &[Value] = match j.get("grades") {
        Some(Value::Arr(a)) => a,
        _ => &[],
    };
    if grades.is_empty() {
        let Value::Obj(mut fields) = exam_overview(&m) else { unreachable!("an object") };
        fields.insert(0, (String::from("exam"), m.to_value()));
        return Ok(json::to_string(&Value::Obj(fields)));
    }
    let mut weeks = vec![m];
    for (k, g) in grades.iter().enumerate() {
        let at = |e: String| format!("더한 학년 {}번째: {e}", k + 1);
        let week = match g.get("week") {
            Some(w @ Value::Obj(_)) => crate::exam::ExamModel::from_value(w).map_err(at)?,
            _ => return Err(at(String::from("고사 주간(\"week\")이 없어요"))),
        };
        let go = crate::exam::ExamDraft {
            skip: strings(g.get("skip")),
            common: strings(g.get("common")),
            title: None,
            ..o.clone()
        };
        weeks.push(crate::exam::reshape(&week, &go).map_err(at)?);
    }
    let mut mg = crate::exam::merge(&weeks, &strings(j.get("shared")))?;
    // named on the page: the school's week too (the grades added keep their own titles)
    if let Some(t) = &o.title {
        mg.model.title = t.clone();
    }
    merged_json(mg)
}

/// `op_exam_roster`: a list of students (bytes of .xlsx, .xls, CSV or pasted text with
/// 학번 and 이름 columns, or 학년·반·번호) and the options of [`exam_draft_options`] → their
/// exam week ([`crate::exam::roster_week`]: every student sits each exam of `common`) as
/// op_exam_draft gives a week, with `table` and `roster` (what was read: `header_row`,
/// `id_columns`, `name_column`, `students`, `grade` from the 학번s or null, `warnings`).
pub fn exam_roster_op(bytes: &[u8], opts: &str) -> Result<String, String> {
    let t = table::read(bytes)?;
    if t.rows.is_empty() {
        return Err("표에 내용이 없어요".into());
    }
    let r = crate::import::roster(&t.rows)?;
    let j = json::parse(opts).unwrap_or(Value::Null);
    let m = crate::exam::roster_week(&r.students, &exam_draft_options(&j))?;
    let Value::Obj(mut fields) = exam_overview(&m) else { unreachable!("an object") };
    fields.insert(0, (String::from("exam"), m.to_value()));
    fields.push((String::from("table"), table_json(&t, Some(r.header))));
    fields.push((
        String::from("roster"),
        json::obj([
            ("header_row", json::int(r.header + 1)),
            ("id_columns", arr(&r.id_cols, |&c| json::s(&col_letter(c)))),
            ("name_column", r.name_col.map_or(Value::Null, |c| json::s(&col_letter(c)))),
            ("students", json::int(r.students.len())),
            ("grade", crate::exam::grade_of(&m).map_or(Value::Null, json::int)),
            ("warnings", arr(&r.warnings, |w| json::s(w))),
        ]),
    ));
    Ok(json::to_string(&Value::Obj(fields)))
}

fn merged_json(mg: crate::exam::Merged) -> Result<String, String> {
    let Value::Obj(mut fields) = exam_overview(&mg.model) else { unreachable!("an object") };
    fields.insert(0, (String::from("exam"), mg.model.to_value()));
    fields.push((
        String::from("renamed"),
        arr(&mg.renamed, |(k, from, to)| {
            json::obj([("week", json::int(k + 1)), ("from", json::s(from)), ("to", json::s(to))])
        }),
    ));
    fields.push((String::from("notes"), arr(&mg.notes, |x| json::s(x))));
    Ok(json::to_string(&Value::Obj(fields)))
}

/// `op_exam_merge`: exam weeks (input: a JSON list of them, as exam-draft writes each, or
/// `{"weeks": [...]}`), options `{"shared": [names], "title"}` → the week of them all
/// ([`crate::exam::merge`]: a school's grades in the same days and periods) as exam-draft
/// gives a week (`exam` and its takers and reasons), with `renamed` (`{"week", "from",
/// "to"}` for each exam named after its grade, weeks counted from 1) and `notes`.
pub fn exam_merge_op(weeks_src: &str, opts: &str) -> Result<String, String> {
    let v = json::parse(weeks_src)
        .map_err(|e| format!("고사 주간 목록이 JSON이 아니에요 ({}번째 바이트: {})", e.pos, e.msg))?;
    let list = match (&v, v.get("weeks")) {
        (Value::Arr(a), _) | (Value::Obj(_), Some(Value::Arr(a))) => a,
        _ => return Err(String::from("고사 주간 목록은 JSON 목록이어야 해요([주간, 주간, ...])")),
    };
    if list.is_empty() {
        return Err(String::from("합칠 고사 주간이 없어요"));
    }
    let weeks = list
        .iter()
        .enumerate()
        .map(|(k, w)| crate::exam::ExamModel::from_value(w).map_err(|e| format!("{}번째 고사 주간: {e}", k + 1)))
        .collect::<Result<Vec<_>, _>>()?;
    let j = json::parse(opts).unwrap_or(Value::Null);
    let mut mg = crate::exam::merge(&weeks, &strings(j.get("shared")))?;
    if let Some(Value::Str(t)) = j.get("title") {
        if !t.trim().is_empty() {
            mg.model.title = t.trim().to_string();
        }
    }
    merged_json(mg)
}

/// `op_exam_bound`: an exam week → exams with their takers and the reasons before solving.
pub fn exam_bound_op(exam_src: &str) -> Result<String, String> {
    Ok(json::to_string(&exam_overview(&read_exam(exam_src)?)))
}

/// A timetable with what the page shows: the grid by day and period, the check, every
/// student day heavier than wanted (the first 2,000), and counts per day.
pub fn exam_result_json(m: &crate::exam::ExamModel, t: &crate::exam::Timetable, r: &crate::exam::ExamReport) -> Value {
    let takers = m.takers();
    let grid = arr(m.slots(), |s| {
        let list: Vec<usize> = (0..m.exams.len()).filter(|&e| t.at[e] == Some(s)).collect();
        json::obj([
            ("day", json::s(&m.days[s.day].name)),
            ("period", json::int(s.period)),
            (
                "exams",
                arr(&list, |&e| json::obj([("exam", json::s(&m.exams[e].id)), ("takers", json::int(takers[e].len()))])),
            ),
            ("sitting", json::int(list.iter().map(|&e| takers[e].len()).sum::<usize>())),
        ])
    });
    let per_day = arr(m.days.iter().enumerate(), |(d, day)| {
        let heavy = r.heavy.iter().filter(|l| l.day == d).count();
        let over = r.over.iter().filter(|l| l.day == d).count();
        json::obj([("day", json::s(&day.name)), ("heavy", json::int(heavy)), ("over", json::int(over))])
    });
    json::obj([
        ("timetable", t.to_value(m)),
        ("grid", grid),
        ("per_day", per_day),
        (
            "report",
            json::obj([
                ("feasible", Value::Bool(r.feasible())),
                ("hard", json::int(r.hard())),
                ("cost", json::int(r.cost)),
                ("heavy_days", json::int(r.heavy.len())),
                ("messages", arr(r.messages(m), |x| json::s(&x))),
            ]),
        ),
        (
            "heavy",
            arr(r.heavy.iter().take(2000), |l| {
                let st = &m.students[l.student];
                json::obj([
                    ("student", json::s(&st.id)),
                    ("name", json::s(&st.name)),
                    ("day", json::s(&m.days[l.day].name)),
                    ("exams", arr(&l.exams, |&e| json::s(&m.exams[e].id))),
                ])
            }),
        ),
    ])
}

/// `op_exam_check`: an exam week (input) and a timetable (options) → the result.
pub fn exam_check_op(exam_src: &str, tt_src: &str) -> Result<String, String> {
    let m = read_exam(exam_src)?;
    let t = crate::exam::Timetable::parse(&m, tt_src)?;
    let r = crate::exam::check(&m, &t);
    Ok(json::to_string(&exam_result_json(&m, &t, &r)))
}

/// For people.
pub fn exam_words(s: &crate::exam::ExamSolved) -> &'static str {
    match (s.status, s.cost) {
        (Status::Optimal, Some(0)) => "모든 학생이 하루 편한 수 안에서 시험을 봐요",
        (Status::Optimal, _) => "하루에 몰리는 시험이 가장 적은 시간표예요 (더 줄일 수 없음을 확인했어요)",
        (Status::Best | Status::Relaxed, _) => "찾은 것 중 가장 좋은 시간표예요 (시간을 더 주면 나아질 수 있어요)",
        (Status::NoPlan, _) => {
            "정한 조건으로는 시간표가 없어요 (시험 날이나 교시를 늘리거나 고정한 시간을 풀어 주세요)"
        }
        (Status::NotFound, _) => "시간 안에 시간표를 찾지 못했어요 (시간을 늘려 주세요)",
    }
}

/// `op_exam_solve` without the memory plumbing, options `{"seconds", "polls", "start"}`
/// (`start`: a timetable to begin from). `progress` gets `{"cost", "timetable"}` of each
/// better timetable.
pub fn exam_solve_op(
    exam_src: &str,
    opts: &str,
    now: &mut dyn FnMut() -> f64,
    progress: &mut dyn FnMut(&str),
) -> Result<String, String> {
    let m = read_exam(exam_src)?;
    let j = json::parse(opts).unwrap_or(Value::Null);
    let o = crate::exam::ExamOptions {
        seconds: match num(j.get("seconds")) {
            Some(s) if s > 0 => (s as f64).min(3600.0),
            _ => 30.0,
        },
        polls: num(j.get("polls")).and_then(|p| u64::try_from(p).ok()).filter(|&p| p > 0),
        start: match j.get("start") {
            Some(x @ (Value::Obj(_) | Value::Arr(_))) => {
                let v = if matches!(x, Value::Arr(_)) { json::obj([("exams", x.clone())]) } else { x.clone() };
                crate::exam::Timetable::from_value(&m, &v).ok()
            }
            _ => None,
        },
    };
    let s = crate::exam::solve(&m, &o, now, &mut |cost, t| {
        let v = json::obj([("cost", json::int(cost)), ("timetable", t.to_value(&m))]);
        progress(&json::to_string(&v));
    });
    let mut fields = vec![
        (String::from("status"), json::s(s.status.code())),
        (String::from("words"), json::s(exam_words(&s))),
        (String::from("cost"), s.cost.map_or(Value::Null, json::int)),
        (String::from("lower_bound"), json::int(s.lower_bound)),
        (
            String::from("bound"),
            json::obj([
                ("none", Value::Bool(s.bound.none)),
                ("cost", json::int(s.bound.cost)),
                ("messages", arr(s.bound.messages(&m), |x| json::s(&x))),
            ]),
        ),
        (
            String::from("size"),
            json::obj([("vars", json::int(s.size.0)), ("hard", json::int(s.size.1)), ("soft", json::int(s.size.2))]),
        ),
        (String::from("elapsed_ms"), json::int(s.elapsed_ms.max(0.0) as u64)),
        (String::from("improvements"), json::int(s.improvements)),
        (String::from("started"), s.started.map_or(Value::Null, json::int)),
    ];
    if let (Some(t), Some(r)) = (&s.timetable, &s.report) {
        fields.push((String::from("result"), exam_result_json(&m, t, r)));
    }
    Ok(json::to_string(&Value::Obj(fields)))
}

/// `op_exam_proctor`: an exam week (input) and a timetable (options, with optional
/// `"title"`, `"first_day"`, the date of the first exam day as `2027-07-06`, and
/// `"seating"`, a seating as exam-rooms writes it) → the workbook the proctor app reads
/// (시험 시간표 with the dates of the school days from `first_day`, else the days' names;
/// 교사 명단 to fill; 고사실 from the homerooms, or with a seating 고사실 사용, its rooms
/// period by period, named `<title> 감독 배정 양식 (고사실 배정).xlsx`) and `{"filename",
/// "size", "sheets", "grades", "rooms", "periods", "uses", "dates", "notes"}`.
pub fn exam_proctor_op(exam_src: &str, tt_src: &str) -> Result<(String, Vec<u8>), String> {
    let mut m = read_exam(exam_src)?;
    let t = crate::exam::Timetable::parse(&m, tt_src)?;
    let j = json::parse(tt_src).unwrap_or(Value::Null);
    if let Some(Value::Str(title)) = j.get("title") {
        if !title.trim().is_empty() {
            m.title = title.trim().to_string();
        }
    }
    let dates = match j.get("first_day") {
        Some(Value::Str(d)) if !d.trim().is_empty() => Some(crate::exam::weekdays_from(d, m.days.len())?),
        None | Some(Value::Null) | Some(Value::Str(_)) => None,
        Some(x) => return Err(format!("first_day는 2027-07-06 같은 날짜여야 하는데 {}이에요", x.type_name())),
    };
    let seated = seating_in(&m, &t, &j)?;
    let b = crate::export::proctor_xlsx(&m, &t, dates.as_deref(), seated.as_ref().map(|(sm, x)| (sm, x)))?;
    let title = if m.title.is_empty() {
        String::from("감독 배정 양식")
    } else {
        format!("{} 감독 배정 양식", m.title)
    };
    let (filename, sheets) = match seated {
        Some(_) => (file_name(&format!("{title} (고사실 배정)"), "xlsx"), crate::export::SEATED_PROCTOR_SHEETS),
        None => (file_name(&title, "xlsx"), crate::export::PROCTOR_SHEETS),
    };
    let strs = |v: &[String]| Value::Arr(v.iter().map(|x| json::s(x)).collect());
    let meta = json::obj([
        ("filename", json::s(&filename)),
        ("size", json::int(b.bytes.len())),
        ("sheets", arr(&sheets, |x| json::s(x))),
        ("grades", Value::Arr(b.grades.iter().map(|&g| json::int(g)).collect())),
        ("rooms", strs(&b.rooms)),
        ("periods", json::int(b.periods)),
        ("uses", json::int(b.uses)),
        ("dates", dates.as_deref().map_or(Value::Null, strs)),
        ("notes", strs(&b.notes)),
    ]);
    Ok((json::to_string(&meta), b.bytes))
}

/// `op_exam_xlsx`: an exam week (input) and a timetable (options, with optional `"title"`,
/// `"notes"` and `"seating"`, a seating as exam-rooms writes it) → the workbook
/// ([`crate::export::SEATED_SHEETS`] with a seating, named `<title> 고사실 배정.xlsx`) and
/// `{"filename", "size", "sheets"}`.
pub fn exam_xlsx_op(exam_src: &str, tt_src: &str) -> Result<(String, Vec<u8>), String> {
    let mut m = read_exam(exam_src)?;
    let t = crate::exam::Timetable::parse(&m, tt_src)?;
    let j = json::parse(tt_src).unwrap_or(Value::Null);
    if let Some(Value::Str(title)) = j.get("title") {
        if !title.trim().is_empty() {
            m.title = title.trim().to_string();
        }
    }
    let notes = strings(j.get("notes"));
    let seated = seating_in(&m, &t, &j)?;
    let bytes = crate::export::exam_xlsx(&m, &t, seated.as_ref().map(|(sm, x)| (sm, x)), &notes);
    let title = if m.title.is_empty() { "고사 시간표" } else { m.title.as_str() };
    let filename = match seated {
        Some(_) => file_name(&format!("{title} 고사실 배정"), "xlsx"),
        None => file_name(title, "xlsx"),
    };
    let sheets: &[&str] = if seated.is_some() { &crate::export::SEATED_SHEETS } else { &crate::export::EXAM_SHEETS };
    let meta = json::obj([
        ("filename", json::s(&filename)),
        ("size", json::int(bytes.len())),
        ("sheets", arr(sheets, |x| json::s(x))),
    ]);
    Ok((json::to_string(&meta), bytes))
}

/// `op_exam_seatmap`: an exam week (input) and a timetable (options, with `"seating"`, a
/// seating as exam-rooms writes it, and optional `"title"` and `"columns"`, the columns of
/// desks (분단) across a room, 1 to [`crate::seatmap::MAX_COLUMNS`], 6 when not given) →
/// the seat charts (좌석 배치도) as one printable HTML page, named `<title> 좌석
/// 배치도.html`, and `{"filename", "size", "charts", "rooms", "students", "columns",
/// "mode", "problems"}`.
pub fn exam_seatmap_op(exam_src: &str, tt_src: &str) -> Result<(String, Vec<u8>), String> {
    let mut m = read_exam(exam_src)?;
    let t = crate::exam::Timetable::parse(&m, tt_src)?;
    let j = json::parse(tt_src).unwrap_or(Value::Null);
    if let Some(Value::Str(title)) = j.get("title") {
        if !title.trim().is_empty() {
            m.title = title.trim().to_string();
        }
    }
    let columns = match j.get("columns") {
        None | Some(Value::Null) => crate::seatmap::DEFAULT_COLUMNS,
        v => match opt_u32(v) {
            Some(c) if (1..=crate::seatmap::MAX_COLUMNS).contains(&c) => c,
            _ => return Err(format!("분단 수(columns)는 1에서 {}까지의 수여야 해요", crate::seatmap::MAX_COLUMNS)),
        },
    };
    let Some((sm, x)) = seating_in(&m, &t, &j)? else {
        return Err(String::from("좌석 배치도에는 고사실 배정(seating)이 있어야 해요: 먼저 고사실을 배정하세요"));
    };
    let map = crate::seatmap::seatmap_html(&m, &sm, &x, columns, &m.title);
    let filename = if m.title.is_empty() {
        String::from("좌석 배치도.html")
    } else {
        file_name(&format!("{} 좌석 배치도", m.title), "html")
    };
    let meta = json::obj([
        ("filename", json::s(&filename)),
        ("size", json::int(map.html.len())),
        ("charts", json::int(map.charts)),
        ("rooms", json::int(map.rooms)),
        ("students", json::int(map.students)),
        ("columns", json::int(columns)),
        ("mode", json::s(sm.setup.rules.mode.code())),
        ("problems", arr(&map.problems, |x| json::s(x))),
    ]);
    Ok((json::to_string(&meta), map.html.into_bytes()))
}

/// `op_exam_slips`: an exam week (input) and a timetable (options, with optional `"title"`
/// and `"seating"`, a seating as exam-rooms writes it) → every student's exam week on a slip
/// (개인별 시험 안내, with the room and seat of each period when there is a seating) as one
/// printable HTML page, named `<title> 개인별 시험 안내.html`, and `{"filename", "size",
/// "students", "left", "classes", "pages", "per_page", "mode", "problems"}` (`mode`: null
/// without a seating). Refused when a student would sit two exams at once.
pub fn exam_slips_op(exam_src: &str, tt_src: &str) -> Result<(String, Vec<u8>), String> {
    let mut m = read_exam(exam_src)?;
    let t = crate::exam::Timetable::parse(&m, tt_src)?;
    let j = json::parse(tt_src).unwrap_or(Value::Null);
    if let Some(Value::Str(title)) = j.get("title") {
        if !title.trim().is_empty() {
            m.title = title.trim().to_string();
        }
    }
    refuse_clash(&m, &t)?;
    let seated = seating_in(&m, &t, &j)?;
    let slips = crate::slips::slips_html(&m, &t, seated.as_ref().map(|(sm, x)| (sm, x)), &m.title);
    let filename = if m.title.is_empty() {
        String::from("개인별 시험 안내.html")
    } else {
        file_name(&format!("{} 개인별 시험 안내", m.title), "html")
    };
    let meta = json::obj([
        ("filename", json::s(&filename)),
        ("size", json::int(slips.html.len())),
        ("students", json::int(slips.students)),
        ("left", json::int(slips.left)),
        ("classes", json::int(slips.classes)),
        ("pages", json::int(slips.pages)),
        ("per_page", json::int(slips.per_page)),
        ("mode", seated.as_ref().map_or(Value::Null, |(sm, _)| json::s(sm.setup.rules.mode.code()))),
        ("problems", arr(&slips.problems, |x| json::s(x))),
    ]);
    Ok((json::to_string(&meta), slips.html.into_bytes()))
}

/// The seating in options (`"seating"`, as exam-rooms writes it), for timetable `t`.
fn seating_in(
    m: &crate::exam::ExamModel,
    t: &crate::exam::Timetable,
    j: &Value,
) -> Result<Option<(crate::seating::SeatModel, crate::seating::Seating)>, String> {
    match j.get("seating") {
        None | Some(Value::Null) => Ok(None),
        Some(v @ Value::Obj(_)) => {
            refuse_clash(m, t)?;
            let (setup, x) = crate::seating::Seating::from_value(m, t, v)?;
            Ok(Some((crate::seating::SeatModel::new(m, t, &setup), x)))
        }
        Some(x) => Err(format!("고사실 배정(seating)은 exam-rooms가 쓴 JSON 객체여야 하는데 {}이에요", x.type_name())),
    }
}

// ---- exam rooms (고사실 배정) ----------------------------------------------------------

/// The timetable in options: `"timetable"`, as exam-solve writes it (`{"exams": [...]}`)
/// or its list; refused when a student would sit two exams at once.
fn timetable_in(m: &crate::exam::ExamModel, j: &Value) -> Result<crate::exam::Timetable, String> {
    let t = match j.get("timetable") {
        Some(x @ Value::Obj(_)) => crate::exam::Timetable::from_value(m, x)?,
        Some(x @ Value::Arr(_)) => crate::exam::Timetable::from_value(m, &json::obj([("exams", x.clone())]))?,
        _ => return Err(String::from("고사 시간표(timetable)가 없어요")),
    };
    refuse_clash(m, &t)?;
    Ok(t)
}

/// Seating needs a timetable in which no student sits two exams at once.
fn refuse_clash(m: &crate::exam::ExamModel, t: &crate::exam::Timetable) -> Result<(), String> {
    let r = crate::exam::check(m, t);
    if let Some(c) = r.clashes.first() {
        let who = c.students.first().map(|&s| &m.students[s]).map_or(String::from("학생"), |st| {
            let more = if c.students.len() > 1 { format!(" 외 {}명", c.students.len() - 1) } else { String::new() };
            let name = if st.name.trim().is_empty() { st.id.clone() } else { format!("{} {}", st.id, st.name.trim()) };
            format!("{name}{more}")
        });
        let (a, b) = (&m.exams[c.exams.0].id, &m.exams[c.exams.1].id);
        return Err(format!(
            "시간표에서 {who}{} {a}{} {b}{} 같은 교시({})에 봐요 (시간표를 먼저 고쳐 주세요)",
            crate::josa(&who, "이", "가"),
            crate::josa(a, "과", "와"),
            crate::josa(b, "을", "를"),
            m.slot_name(c.slot)
        ));
    }
    Ok(())
}

fn read_options(opts: &str, what: &str) -> Result<Value, String> {
    json::parse(opts).map_err(|e| format!("{what}이 JSON이 아니에요 ({}번째 바이트: {})", e.pos, e.msg))
}

/// What any seating needs, per period.
fn seat_bound_json(m: &crate::exam::ExamModel, sm: &crate::seating::SeatModel, b: &crate::seating::SeatBound) -> Value {
    json::obj([
        ("students", json::int(b.students)),
        ("seats", json::int(b.seats)),
        ("short", arr(&b.short, |x| json::s(x))),
        ("cost", json::int(b.cost)),
        (
            "periods",
            arr(b.periods.iter().enumerate(), |(i, p)| {
                let slot = sm.slots[i];
                json::obj([
                    ("day", json::s(&m.days[slot.day].name)),
                    ("period", json::int(slot.period)),
                    ("sitting", json::int(p.sitting)),
                    ("present", json::int(p.present)),
                    ("exam_rooms", json::int(p.exam_rooms)),
                    ("rooms", json::int(p.rooms)),
                    ("staff", json::int(p.staff)),
                ])
            }),
        ),
    ])
}

/// A seating with what the page shows: the seating itself (with its setup), the check,
/// each period's proctors against what any seating needs, and each room's use.
pub fn seat_result_json(
    m: &crate::exam::ExamModel,
    sm: &crate::seating::SeatModel,
    b: &crate::seating::SeatBound,
    x: &crate::seating::Seating,
    r: &crate::seating::SeatReport,
) -> Value {
    let periods = arr(0..sm.slots.len(), |i| {
        let slot = sm.slots[i];
        let used: Vec<&crate::seating::RoomUse> = r.uses.iter().flatten().filter(|u| u.slot == i).collect();
        json::obj([
            ("day", json::s(&m.days[slot.day].name)),
            ("period", json::int(slot.period)),
            ("sitting", json::int(b.periods[i].sitting)),
            ("present", json::int(b.periods[i].present)),
            ("rooms", json::int(used.len())),
            ("exam_rooms", json::int(used.iter().filter(|u| !u.exams.is_empty()).count())),
            ("staff", json::int(r.staff[i])),
            ("bound", json::int(b.periods[i].staff)),
        ])
    });
    let rooms = arr(sm.setup.rooms.iter().enumerate(), |(k, room)| {
        json::obj([
            ("name", json::s(&room.name)),
            ("seats", json::int(room.seats)),
            ("students", json::int(r.counts[k])),
            ("staff", json::int(r.uses[k].iter().map(|u| u64::from(u.staff)).sum::<u64>())),
            (
                "uses",
                arr(&r.uses[k], |u| {
                    let slot = sm.slots[u.slot];
                    json::obj([
                        ("day", json::s(&m.days[slot.day].name)),
                        ("period", json::int(slot.period)),
                        (
                            "exams",
                            arr(&u.exams, |&(e, n)| {
                                json::obj([("exam", json::s(&m.exams[e].id)), ("count", json::int(n))])
                            }),
                        ),
                        ("study", json::int(u.study)),
                        ("staff", json::int(u.staff)),
                    ])
                }),
            ),
        ])
    });
    json::obj([
        ("seating", x.to_value(m, sm)),
        (
            "report",
            json::obj([
                ("ok", Value::Bool(r.ok())),
                ("problems", arr(&r.problems, |p| json::s(p))),
                ("cost", json::int(r.cost)),
                ("spread", json::int(r.spread)),
            ]),
        ),
        ("periods", periods),
        ("rooms", rooms),
    ])
}

/// For people.
pub fn seat_words(s: &crate::seating::SeatSolved, mode: crate::seating::Mode) -> String {
    match (s.status, s.cost) {
        (Status::Optimal, _) => String::from("감독이 가장 적게 드는 배치예요 (더 줄일 수 없음을 확인했어요)"),
        (Status::Best | Status::Relaxed, Some(c)) => {
            let gap = c.saturating_sub(s.bound.cost);
            match mode {
                crate::seating::Mode::Fixed => format!(
                    "찾은 것 중 감독이 가장 적게 드는 배치예요 (하한보다 {gap}회 많아요. 하한은 교시마다 옮겨 앉을 때의 수라, 고사실을 고정하면 닿지 못할 수 있어요)"
                ),
                crate::seating::Mode::Move => {
                    format!("찾은 것 중 감독이 가장 적게 드는 배치예요 (하한보다 {gap}회 많아요)")
                }
            }
        }
        (Status::NoPlan, _) => String::from("정한 고사실로는 모두 앉힐 수 없어요 (고사실이나 좌석을 늘려 주세요)"),
        _ => String::from("시간 안에 배치를 찾지 못했어요 (시간을 늘려 주세요)"),
    }
}

/// `op_exam_rooms` without the memory plumbing: an exam week (input) and options
/// `{"timetable", "rooms", "seats", "mode", "own_room", "study", "exam_staff",
/// "study_staff", "seconds", "polls"}` (the setup as [`crate::seating::Setup::from_value`]
/// reads it) → `{"status", "words", "cost", "lower_bound", "bound", "start", "moves",
/// "elapsed_ms", "result"}`. `progress` gets `{"cost"}` of each better seating.
pub fn exam_rooms_op(
    exam_src: &str,
    opts: &str,
    now: &mut dyn FnMut() -> f64,
    progress: &mut dyn FnMut(&str),
) -> Result<String, String> {
    let m = read_exam(exam_src)?;
    let j = read_options(opts, "고사실 배정 설정")?;
    let t = timetable_in(&m, &j)?;
    let setup = crate::seating::Setup::from_value(&m, &j)?;
    let sm = crate::seating::SeatModel::new(&m, &t, &setup);
    let o = crate::seating::SeatOptions {
        seconds: match num(j.get("seconds")) {
            Some(s) if s > 0 => (s as f64).min(3600.0),
            _ => 10.0,
        },
        polls: num(j.get("polls")).and_then(|p| u64::try_from(p).ok()).filter(|&p| p > 0),
    };
    let s = crate::seating::solve(&m, &sm, &o, now, &mut |c| {
        progress(&json::to_string(&json::obj([("cost", json::int(c))])));
    });
    let mut fields = vec![
        (String::from("status"), json::s(s.status.code())),
        (String::from("words"), json::s(&seat_words(&s, setup.rules.mode))),
        (String::from("mode"), json::s(setup.rules.mode.code())),
        (String::from("cost"), s.cost.map_or(Value::Null, json::int)),
        (String::from("lower_bound"), json::int(s.bound.cost)),
        (String::from("bound"), seat_bound_json(&m, &sm, &s.bound)),
        (String::from("start"), s.start.map_or(Value::Null, json::int)),
        (String::from("moves"), json::int(s.moves)),
        (String::from("elapsed_ms"), json::int(s.elapsed_ms.max(0.0) as u64)),
    ];
    if let (Some(x), Some(r)) = (&s.seating, &s.report) {
        fields.push((String::from("result"), seat_result_json(&m, &sm, &s.bound, x, r)));
    }
    Ok(json::to_string(&Value::Obj(fields)))
}

/// `op_exam_rooms_check`: an exam week (input) and options, a seating as exam-rooms writes
/// it with `"timetable"` → `{"bound", "result"}`.
pub fn exam_rooms_check_op(exam_src: &str, opts: &str) -> Result<String, String> {
    let m = read_exam(exam_src)?;
    let j = read_options(opts, "고사실 배정 파일")?;
    let t = timetable_in(&m, &j)?;
    let (setup, x) = crate::seating::Seating::from_value(&m, &t, &j)?;
    let sm = crate::seating::SeatModel::new(&m, &t, &setup);
    let b = crate::seating::bound(&m, &sm);
    let r = crate::seating::check(&m, &sm, &x);
    Ok(json::to_string(&json::obj([
        ("mode", json::s(setup.rules.mode.code())),
        ("bound", seat_bound_json(&m, &sm, &b)),
        ("result", seat_result_json(&m, &sm, &b, &x, &r)),
    ])))
}
