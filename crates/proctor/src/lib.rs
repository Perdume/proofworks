//! 시험 감독 배정 (proctor): who proctors which exam room or corridor in each period of a
//! school's exam week, in the browser, without sending the teacher list anywhere.
//!
//! - [`read`]: the timetable, the teacher list and the rooms from an Excel workbook (the
//!   template from [`read::template`], or a school's own sheet), CSV in any Korean encoding,
//!   or a range pasted from a spreadsheet.
//! - [`problem`]: the timetable, rooms, corridors, teachers (subjects, homeroom, 감면 %,
//!   days and periods off), parents who help (학부모 감독: 부감독 only, never in the room of
//!   their child's class, as many duties as they offered) and the rules: no proctoring during
//!   one's own subject's exam, not in one's homeroom, at most n a day, at most n periods in a
//!   row, duties fixed by hand.
//! - [`model`]: who works when as clauses for [`satkit`], each rule behind a selector, fair
//!   shares as weighted soft clauses (MaxSAT).
//! - [`rooms`]: the room and 정/부 of each room proctor, a matching per slot.
//! - [`solve`]: a timetable that keeps every rule, shares optimised; or, when none exists,
//!   the rules that clash, in words, with a checked DRAT proof.
//! - [`check`]: the independent checker (rules read straight from the problem), run on every
//!   answer and on every hand edit; and what changed from a previous timetable.
//!
//! 바뀐 곳만 고치기 (a teacher away after the rota went out): a problem with `from`, the
//! timetable handed out, is solved keeping every rule while changing the fewest places, then
//! as fairly as can be ([`model`] keeps each place by a soft clause heavier than all the fair
//! shares together; [`rooms`] keeps each teacher in their room), and the answer lists the
//! posts that changed hands ([`change_list`]).
//! - [`swap`]: 맞바꾸기 찾기, who could take one duty off a teacher's hands (cover it, or
//!   swap one of theirs) with every rule kept, the fairest first.
//! - [`export`]: the timetables as an Excel workbook (by teacher, by room) and each
//!   teacher's duties as a calendar file (.ics).
//!
//! [`run`] is the one entry point of the command line and the WebAssembly module: an
//! operation name, input bytes and JSON options in, JSON metadata and bytes out.
#![deny(unsafe_code)]

pub mod check;
pub mod export;
pub mod json;
pub mod model;
pub mod problem;
pub mod read;
pub mod rooms;
pub mod solve;
pub mod swap;
pub mod text;
#[cfg(target_arch = "wasm32")]
pub mod wasm;

use json::{Json, push_str};
use model::Origin;
use problem::{Duty, Place, Problem, SubjectRule};
use solve::{Answer, Stats};

/// An operation's result: metadata (a JSON object) and the bytes it produced.
pub struct Output {
    /// JSON object text.
    pub meta: String,
    /// Bytes produced (a file to save), often empty.
    pub data: Vec<u8>,
}

fn error(message: &str) -> Output {
    let mut m = String::from("{\"error\":");
    push_str(&mut m, message);
    m.push('}');
    Output { meta: m, data: Vec::new() }
}

/// `[u32 LE: JSON length][JSON][bytes]`, what the WebAssembly operations return.
pub fn frame(o: &Output) -> Vec<u8> {
    let mut v = Vec::with_capacity(4 + o.meta.len() + o.data.len());
    v.extend_from_slice(&(o.meta.len() as u32).to_le_bytes());
    v.extend_from_slice(o.meta.as_bytes());
    v.extend_from_slice(&o.data);
    v
}

/// Run operation `op` on `input` with JSON options `opts`:
///
/// | op | input | result |
/// |---|---|---|
/// | `read` | a workbook, CSV or pasted text (`opts.kind`: `timetable`, `teachers`, `rooms`) | the exams, teachers and rooms found |
/// | `template` | — | the template workbook (.xlsx) |
/// | `prepare` | problem JSON | the problem as read (slots, posts, fair shares) and clashes found by counting |
/// | `solve` | problem JSON | the duties and the checks, or the clashing rules; with `from` (a timetable to change as little as possible) also what changed |
/// | `check` | `{problem, duties}` | checks of a (hand-edited) timetable; what changed when the problem has `from` |
/// | `offers` | `{problem, duties, duty}` | 맞바꾸기 찾기: who could take duty `duty` (an index) with every rule kept, covering it or handing one of theirs back, and the change in the shares' cost ([`swap::offers`]) |
/// | `xlsx` | `{problem, duties, title}` | the timetables as `.xlsx` |
/// | `ics` | `{problem, duties, teacher, stamp}` | one teacher's `.ics`, or all in a `.zip` |
pub fn run(op: &str, input: &[u8], opts: &[u8]) -> Output {
    let opts = std::str::from_utf8(opts).ok().and_then(|t| json::parse(t).ok()).unwrap_or(Json::Obj(Vec::new()));
    match op {
        "read" => match read::read(input, opts.get("kind").and_then(Json::as_str)) {
            Ok(r) => Output { meta: read::to_json(&r), data: Vec::new() },
            Err(e) => error(&e),
        },
        "template" => Output {
            meta: "{\"filename\":\"시험 감독 배정 양식.xlsx\",\"mime\":\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet\"}".into(),
            data: read::template(),
        },
        "prepare" => with_json(input, |j| {
            let p = problem::from_json(j)?;
            let mut m = String::from("{");
            info_json(&mut m, &p);
            m.push_str(",\"precheck\":");
            match solve::precheck(&p) {
                Some(a) => answer_conflict_json(&mut m, &p, &a),
                None => m.push_str("null"),
            }
            m.push_str(",\"warnings\":");
            strings_json(&mut m, &p.warnings);
            m.push('}');
            Ok(Output { meta: m, data: Vec::new() })
        }),
        "solve" => with_json(input, |j| {
            let p = problem::from_json(j)?;
            Ok(Output { meta: solve_json(&p), data: Vec::new() })
        }),
        "check" => with_json(input, |j| {
            let p = problem::from_json(j.get("problem").ok_or("problem이 없어요")?)?;
            let duties = duties_from(j.get("duties").ok_or("duties가 없어요")?, &p)?;
            let mut m = String::from("{");
            checks_json(&mut m, &p, &duties);
            if p.repairing() {
                m.push(',');
                changes_json(&mut m, &p, &duties);
            }
            m.push('}');
            Ok(Output { meta: m, data: Vec::new() })
        }),
        "offers" => with_json(input, |j| {
            let p = problem::from_json(j.get("problem").ok_or("problem이 없어요")?)?;
            let duties = duties_from(j.get("duties").ok_or("duties가 없어요")?, &p)?;
            let k = j.get("duty").and_then(Json::as_usize).ok_or("duty(바꿀 감독의 번호)가 없어요")?;
            if k >= duties.len() {
                return Err(format!("duty {k}: 감독은 {}개예요", duties.len()));
            }
            let r = check::check(&p, &duties);
            let mut m = format!("{{\"duty\":{k},\"ok\":{},\"cost\":{},\"offers\":[", r.ok(), swap::cost(&p, &r.tally));
            for (i, o) in swap::offers(&p, &duties, k).iter().enumerate() {
                if i > 0 {
                    m.push(',');
                }
                let back = o.back.map_or_else(|| "null".to_string(), |e| e.to_string());
                m.push_str(&format!("{{\"teacher\":{},\"back\":{back},\"delta\":{}}}", o.teacher, o.delta));
            }
            m.push_str("]}");
            Ok(Output { meta: m, data: Vec::new() })
        }),
        "xlsx" => with_json(input, |j| {
            let p = problem::from_json(j.get("problem").ok_or("problem이 없어요")?)?;
            let duties = duties_from(j.get("duties").ok_or("duties가 없어요")?, &p)?;
            let title = title_of(j);
            let data = export::xlsx(&p, &duties, &title);
            let mut m = String::from("{\"filename\":");
            push_str(&mut m, &format!("{}.xlsx", export::file_stem(&title)));
            m.push_str(",\"mime\":\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet\"}");
            Ok(Output { meta: m, data })
        }),
        "ics" => with_json(input, |j| {
            let p = problem::from_json(j.get("problem").ok_or("problem이 없어요")?)?;
            let duties = duties_from(j.get("duties").ok_or("duties가 없어요")?, &p)?;
            let stamp = j.get("stamp").and_then(Json::as_str).unwrap_or("20260101T000000Z").to_string();
            let title = title_of(j);
            match j.get("teacher").and_then(Json::as_usize) {
                Some(t) if t < p.teachers.len() => {
                    let data = export::ics(&p, &duties, t, &title, &stamp)?;
                    let mut m = String::from("{\"filename\":");
                    push_str(&mut m, &format!("{}.ics", export::file_stem(&format!("{} 감독", p.teachers[t].name))));
                    m.push_str(",\"mime\":\"text/calendar\"}");
                    Ok(Output { meta: m, data })
                }
                Some(_) => Err("teacher가 명단 밖이에요".into()),
                None => {
                    let data = export::ics_zip(&p, &duties, &title, &stamp)?;
                    let mut m = String::from("{\"filename\":");
                    push_str(&mut m, &format!("{} 교사별 일정.zip", export::file_stem(&title)));
                    m.push_str(",\"mime\":\"application/zip\"}");
                    Ok(Output { meta: m, data })
                }
            }
        }),
        "version" => Output { meta: format!("{{\"proctor\":\"{}\"}}", env!("CARGO_PKG_VERSION")), data: Vec::new() },
        _ => error(&format!("모르는 작업: {op}")),
    }
}

fn with_json(input: &[u8], f: impl FnOnce(&Json) -> Result<Output, String>) -> Output {
    let text = match std::str::from_utf8(input) {
        Ok(t) => t,
        Err(_) => return error("입력이 UTF-8 JSON이 아니에요"),
    };
    match json::parse(text).and_then(|j| f(&j)) {
        Ok(o) => o,
        Err(e) => error(&e),
    }
}

fn title_of(j: &Json) -> String {
    match j.get("title").and_then(Json::as_str).map(str::trim) {
        Some(t) if !t.is_empty() => t.to_string(),
        _ => String::from("시험 감독 배정표"),
    }
}

/// Read `[{slot, place, role, teacher}, ...]`.
pub fn duties_from(j: &Json, p: &Problem) -> Result<Vec<Duty>, String> {
    let mut v = Vec::new();
    for (i, d) in j.as_arr().ok_or("duties는 배열이에요")?.iter().enumerate() {
        v.push(problem::duty_from_json(d, p).map_err(|e| format!("감독 {}번째: {e}", i + 1))?);
    }
    Ok(v)
}

fn strings_json(m: &mut String, v: &[String]) {
    m.push('[');
    for (i, w) in v.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        push_str(m, w);
    }
    m.push(']');
}

/// `x` to two places, without a fraction when whole (as the page and the sheets show
/// shares and 지난 감독).
pub fn fmt_f(x: f64) -> String {
    let r = (x * 100.0).round() / 100.0;
    if r.fract() == 0.0 { format!("{}", r as i64) } else { format!("{r}") }
}

/// The problem as read: days, slots (posts, who is free), places, teachers (fair shares).
pub fn info_json(m: &mut String, p: &Problem) {
    let cap = model::caps(p);
    let (target, level) = model::shares(p, &cap);
    let prior = model::priors(p);
    m.push_str("\"days\":[");
    for (i, d) in p.days.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        m.push_str("{\"key\":");
        push_str(m, &d.key);
        m.push_str(",\"label\":");
        push_str(m, &d.label);
        m.push_str(",\"date\":");
        match d.date {
            Some(x) => push_str(m, &match x.year {
                Some(y) => format!("{y:04}-{:02}-{:02}", x.month, x.day),
                None => format!("{:02}-{:02}", x.month, x.day),
            }),
            None => m.push_str("null"),
        }
        m.push('}');
    }
    m.push_str("],\"slots\":[");
    for s in 0..p.slots.len() {
        if s > 0 {
            m.push(',');
        }
        let sl = &p.slots[s];
        m.push_str(&format!("{{\"day\":{},\"period\":{},\"label\":", sl.day, sl.period));
        push_str(m, &p.slot_label(s));
        m.push_str(",\"start\":");
        match sl.start {
            Some(x) => push_str(m, &text::hhmm(x)),
            None => m.push_str("null"),
        }
        m.push_str(",\"end\":");
        match sl.end {
            Some(x) => push_str(m, &text::hhmm(x)),
            None => m.push_str("null"),
        }
        m.push_str(",\"exams\":[");
        for (k, e) in sl.exams.iter().enumerate() {
            if k > 0 {
                m.push(',');
            }
            m.push_str(&format!("[{},", e.0));
            push_str(m, &e.1);
            m.push(']');
        }
        let free = (0..p.teachers.len()).filter(|&t| p.can_work(t, s)).count();
        m.push_str(&format!("],\"posts\":{},\"room_posts\":{},\"free\":{},\"first\":{},\"last\":{}}}", p.posts(s), p.room_posts(s), free, p.is_first(s), p.is_last(s)));
    }
    m.push_str("],\"places\":[");
    for (r, room) in p.rooms.iter().enumerate() {
        if r > 0 {
            m.push(',');
        }
        m.push_str("{\"kind\":\"room\",\"name\":");
        push_str(m, &room.name);
        m.push_str(&format!(",\"grade\":{},\"chief\":{},\"assistant\":{}", room.grade, room.chief, room.assistant));
        if !room.uses.is_empty() {
            // slot by slot: null where the room is not used
            m.push_str(",\"uses\":[");
            for (s, u) in room.uses.iter().enumerate() {
                if s > 0 {
                    m.push(',');
                }
                let Some(u) = u else {
                    m.push_str("null");
                    continue;
                };
                m.push_str(&format!("{{\"chief\":{},\"assistant\":{},\"subjects\":", u.chief, u.assistant));
                strings_json(m, &u.subjects);
                m.push_str(",\"classes\":");
                strings_json(m, &u.classes.iter().map(|&c| text::class_name(c)).collect::<Vec<_>>());
                m.push('}');
            }
            m.push(']');
        }
        m.push('}');
    }
    for (h, hall) in p.halls.iter().enumerate() {
        if h > 0 || !p.rooms.is_empty() {
            m.push(',');
        }
        m.push_str("{\"kind\":\"hall\",\"name\":");
        push_str(m, &hall.name);
        m.push_str(",\"grades\":[");
        m.push_str(&hall.grades.iter().map(|g| g.to_string()).collect::<Vec<_>>().join(","));
        m.push_str(&format!("],\"count\":{}}}", hall.count));
    }
    m.push_str("],\"teachers\":[");
    for (t, x) in p.teachers.iter().enumerate() {
        if t > 0 {
            m.push(',');
        }
        m.push_str("{\"name\":");
        push_str(m, &x.name);
        m.push_str(",\"subjects\":");
        strings_json(m, &x.subjects);
        m.push_str(",\"homeroom\":");
        match x.homeroom {
            Some(r) => m.push_str(&r.to_string()),
            None => m.push_str("null"),
        }
        m.push_str(",\"homeroom_text\":");
        push_str(m, &x.homeroom_text);
        m.push_str(&format!(",\"reduce\":{},\"off\":[", x.reduce));
        let off: Vec<String> = (0..p.slots.len()).filter(|&s| x.off[s]).map(|s| s.to_string()).collect();
        m.push_str(&off.join(","));
        m.push_str("],\"off_text\":");
        push_str(m, &x.off_text);
        m.push_str(&format!(",\"target\":{},\"cap\":{}", fmt_f(target[t]), cap[t]));
        if p.has_prior() && !x.parent {
            // 지난 감독 as counted: as written, or the others' average (prior_avg) for a blank
            m.push_str(&format!(",\"prior\":{}", fmt_f(prior[t])));
            if x.prior.is_none() {
                m.push_str(",\"prior_avg\":true");
            }
        }
        if x.parent {
            // a parent: the duties they take; off_text is when they come, homeroom_text the
            // child's class as written
            m.push_str(&format!(",\"parent\":true,\"need\":{}", p.need(t)));
        }
        m.push('}');
    }
    let total: usize = (0..p.slots.len()).map(|s| p.posts(s)).sum();
    if p.has_prior() && level < 1e8 {
        // the year's duties of a teacher without 감면 who can take their share
        m.push_str(&format!("],\"level\":{}", fmt_f(level)));
        m.push_str(",\"total_posts\":");
    } else {
        m.push_str("],\"total_posts\":");
    }
    m.push_str(&format!(
        "{total},\"rules\":{{\"own_subject\":\"{}\",\"homeroom\":{},\"max_per_day\":{},\"max_consecutive\":{}}}",
        p.own_subject.name(),
        p.homeroom,
        p.max_day,
        p.max_run
    ));
}

fn origin_json(m: &mut String, p: &Problem, o: Origin) {
    let (kind, index) = match o {
        Origin::Need(s) => ("need", s),
        Origin::Teacher(t) => ("teacher", t),
        Origin::Subject(s) => ("subject", s),
        Origin::Homeroom(s) => ("homeroom", s),
        Origin::Daily(d) => ("daily", d),
        Origin::Run(d) => ("run", d),
        Origin::Lock(i) => ("lock", i),
    };
    m.push_str(&format!("{{\"kind\":\"{kind}\",\"index\":{index},\"label\":"));
    push_str(m, &solve::origin_label(p, o));
    m.push('}');
}

fn answer_conflict_json(m: &mut String, p: &Problem, a: &Answer) {
    if let Answer::Conflict { rules, reason, minimal, proof } = a {
        m.push_str("{\"rules\":[");
        for (i, o) in rules.iter().enumerate() {
            if i > 0 {
                m.push(',');
            }
            origin_json(m, p, *o);
        }
        m.push_str("],\"reason\":");
        match reason {
            Some(r) => push_str(m, r),
            None => m.push_str("null"),
        }
        m.push_str(&format!(",\"minimal\":{minimal},\"proof\":"));
        match proof {
            Some(pr) => m.push_str(&format!("{{\"verified\":{},\"lemmas\":{},\"bytes\":{}}}", pr.verified, pr.lemmas, pr.bytes)),
            None => m.push_str("null"),
        }
        m.push('}');
    } else {
        m.push_str("null");
    }
}

/// `"ok":..,"violations":[..],"tally":[..]` for a list of duties.
pub fn checks_json(m: &mut String, p: &Problem, duties: &[Duty]) -> bool {
    let r = check::check(p, duties);
    let ok = r.ok();
    m.push_str(&format!("\"ok\":{ok},\"violations\":["));
    for (i, v) in r.violations.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        m.push_str(&format!("{{\"rule\":\"{}\",\"slot\":", v.rule));
        match v.slot {
            Some(s) => m.push_str(&s.to_string()),
            None => m.push_str("null"),
        }
        m.push_str(",\"teacher\":");
        match v.teacher {
            Some(t) => m.push_str(&t.to_string()),
            None => m.push_str("null"),
        }
        m.push_str(",\"text\":");
        push_str(m, &v.text);
        m.push('}');
    }
    m.push_str("],\"tally\":[");
    for (t, x) in r.tally.iter().enumerate() {
        if t > 0 {
            m.push(',');
        }
        m.push_str(&format!(
            "{{\"count\":{},\"first\":{},\"last\":{},\"chief\":{},\"assistant\":{},\"hall\":{},\"repeats\":{}}}",
            x.count, x.first, x.last, x.chief, x.assistant, x.hall, x.repeats
        ));
    }
    m.push(']');
    ok
}

/// 바뀐 곳만 고치기: the posts that changed hands from the previous timetable ([`check::changes`]),
/// a post of someone no longer on the list with their name, and how many places changed
/// (theirs included).
pub fn change_list<'a>(p: &'a Problem, duties: &[Duty]) -> (Vec<(check::Change, Option<&'a str>)>, usize) {
    let (list, n) = check::changes(&p.from, duties);
    let mut rows: Vec<(check::Change, Option<&str>)> = list.into_iter().map(|c| (c, None)).collect();
    for (slot, place, role, name) in &p.from_gone {
        let key = (*slot, *place, *role);
        match rows.iter_mut().find(|(c, g)| (c.slot, c.place, c.role) == key && c.before.is_none() && g.is_none()) {
            Some(row) => row.1 = Some(name.as_str()),
            None => {
                // in order: by slot, then rooms before corridors, then 정 before 부
                let at = rows.iter().position(|(c, _)| (c.slot, c.place, c.role) > key).unwrap_or(rows.len());
                rows.insert(at, (check::Change { slot: *slot, place: *place, role: *role, before: None, after: None }, Some(name.as_str())));
            }
        }
    }
    (rows, n + p.from_gone.len())
}

/// [`change_list`] in words, a row per post: when (`12/14(월) 1교시`), where (`1-3 정`,
/// `1층 복도`), who before and who now (`-`: nobody; `(학부모)` after a parent's name, `(명단에서
/// 빠짐)` after someone no longer on the list).
pub fn change_rows(p: &Problem, duties: &[Duty]) -> Vec<[String; 4]> {
    let name = |t: Option<usize>| {
        t.map_or_else(|| "-".to_string(), |t| if p.teachers[t].parent { format!("{}(학부모)", p.teachers[t].name) } else { p.teachers[t].name.clone() })
    };
    change_list(p, duties)
        .0
        .iter()
        .map(|(c, gone)| {
            let before = gone.map_or_else(|| name(c.before), |g| format!("{g}(명단에서 빠짐)"));
            let d = Duty { slot: c.slot, place: c.place, role: c.role, teacher: 0 };
            [p.slot_label(c.slot), duty_cell(p, &d), before, name(c.after)]
        })
        .collect()
}

/// `"changed":n,"changes":[{"slot","place","role","before","after"}..]` ([`change_list`]); a
/// post of someone no longer on the list has `"before":null` and `"gone"`, their name.
fn changes_json(m: &mut String, p: &Problem, duties: &[Duty]) {
    let (rows, n) = change_list(p, duties);
    let who = |t: Option<usize>| t.map_or_else(|| "null".to_string(), |t| t.to_string());
    m.push_str(&format!("\"changed\":{n},\"changes\":["));
    for (i, (c, gone)) in rows.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        m.push_str(&format!("{{\"slot\":{},\"place\":{},\"role\":\"{}\",\"before\":{},\"after\":{}", c.slot, p.place_index(c.place), c.role.name(), who(c.before), who(c.after)));
        if let Some(g) = gone {
            m.push_str(",\"gone\":");
            push_str(m, g);
        }
        m.push('}');
    }
    m.push(']');
}

fn stats_json(m: &mut String, s: &Stats) {
    m.push_str(&format!(
        "\"stats\":{{\"vars\":{},\"clauses\":{},\"soft\":{},\"conflicts\":{},\"sat_calls\":{},\"late_cuts\":{}}}",
        s.vars, s.clauses, s.soft, s.conflicts, s.sat_calls, s.late_cuts
    ));
}

/// Solve `p` and describe the answer as JSON (what the page shows).
pub fn solve_json(p: &Problem) -> String {
    let (answer, stats) = solve::solve(p);
    let mut m = String::from("{");
    match &answer {
        Answer::Assigned { duties, optimal, cost, lower_bound } => {
            let mut body = String::new();
            let ok = checks_json(&mut body, p, duties);
            if ok {
                m.push_str("\"status\":\"assigned\",");
            } else {
                // never show a timetable that breaks a rule as if it kept them
                m.push_str("\"status\":\"error\",\"error\":\"검사기가 규칙을 어긴 배정을 찾아 내보내지 않았어요\",");
            }
            m.push_str("\"duties\":[");
            for (i, d) in duties.iter().enumerate() {
                if i > 0 {
                    m.push(',');
                }
                problem::duty_json(&mut m, p, d);
            }
            let opt = match optimal {
                Some(true) => "true",
                Some(false) => "false",
                None => "null",
            };
            m.push_str(&format!("],\"optimal\":{opt},\"cost\":{cost},\"lower_bound\":{lower_bound},"));
            if p.repairing() {
                changes_json(&mut m, p, duties);
                m.push(',');
            }
            m.push_str(&body);
            m.push(',');
        }
        Answer::Conflict { .. } => {
            m.push_str("\"status\":\"conflict\",\"conflict\":");
            answer_conflict_json(&mut m, p, &answer);
            m.push(',');
        }
        Answer::Unknown => m.push_str("\"status\":\"unknown\","),
    }
    m.push_str(&format!("\"seed\":{},\"effort\":{},\"polls\":{},\"warnings\":", p.seed, p.effort, p.polls));
    strings_json(&mut m, &p.warnings);
    m.push(',');
    stats_json(&mut m, &stats);
    m.push('}');
    m
}

/// Rule summary in words (for the command line and the page's 규칙 줄).
pub fn rules_words(p: &Problem) -> Vec<String> {
    let mut v = Vec::new();
    let seated = p.seated();
    match p.own_subject {
        SubjectRule::Slot => v.push("자기 과목 시험 시간에는 감독하지 않아요".to_string()),
        SubjectRule::Grade if seated => v.push("자기 과목 시험을 보는 고사실은 감독하지 않아요".to_string()),
        SubjectRule::Grade => v.push("자기 과목 시험을 보는 학년은 감독하지 않아요".to_string()),
        SubjectRule::Off => {}
    }
    if p.homeroom {
        v.push(if seated { "담임 반 학생이 있는 고사실은 감독하지 않아요" } else { "담임 반 고사실은 감독하지 않아요" }.to_string());
    }
    if p.max_day > 0 {
        v.push(format!("하루 최대 {}번", p.max_day));
    }
    if p.max_run > 0 {
        v.push(format!("연속 최대 {}교시", p.max_run));
    }
    if p.has_parents() {
        v.push(if seated { "학부모는 부감독만, 자녀 반 학생이 있는 고사실은 맡지 않아요" } else { "학부모는 부감독만, 자녀 반 고사실은 맡지 않아요" }.to_string());
    }
    if p.has_prior() {
        v.push("지난 감독까지 더해 한 해 횟수를 고르게".to_string());
    }
    v
}

/// Where a duty is, in words: `1-3 정`, `1층 복도`.
pub fn duty_cell(p: &Problem, d: &Duty) -> String {
    match d.place {
        Place::Room(r) => {
            if p.has_assistant(d.slot, r) {
                format!("{} {}", p.rooms[r].name, if d.role == problem::Role::Chief { "정" } else { "부" })
            } else {
                p.rooms[r].name.clone()
            }
        }
        Place::Hall(h) => p.halls[h].name.clone(),
    }
}
