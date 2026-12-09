//! 자리 배치·모둠 편성 (seatplan): seat a class or split it into groups under the teacher's
//! rules, in the browser, without sending the class list anywhere.
//!
//! - [`roster`]: read the class list (Excel, CSV in any Korean encoding, a pasted range,
//!   one name per line).
//! - [`problem`]: the room or the groups, and the rules: keep apart, keep together, front
//!   rows, fixed seat or group, not last time's partners, spread genders and levels.
//! - [`model`]: the problem as clauses for [`satkit`], each rule behind a selector.
//! - [`solve`]: an arrangement that keeps every rule, preferences optimised by MaxSAT; or,
//!   when none exists, the rules that clash (every one of them needed for the clash) with a
//!   checked DRAT proof.
//! - [`check`]: the independent checker, which reads an arrangement and checks every rule
//!   from the room's geometry (the gate runs it on every answer).
//! - [`export`]: the chart as an Excel file, and a record file for next time.
//!
//! [`run`] is the one entry point of the command line and the WebAssembly module: an
//! operation name, input bytes and JSON options in, JSON metadata and bytes out.
#![deny(unsafe_code)]

pub mod check;
pub mod export;
pub mod json;
pub mod model;
pub mod problem;
pub mod roster;
pub mod solve;
#[cfg(target_arch = "wasm32")]
pub mod wasm;

use check::Arrangement;
use json::{Json, push_str};
use model::Origin;
use problem::{Mode, Problem};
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
/// | `roster` | class list file | students found, columns, notes |
/// | `solve` | problem JSON | arrangement and checks, or the clashing rules |
/// | `check` | `{problem, result}` | checks of a (hand-edited) arrangement |
/// | `xlsx` | `{problem, result, desk, title}` | the chart as an `.xlsx` |
/// | `record` | `{problem, result, title, saved}` | record file for next time |
/// | `load` | record file | its problem, arrangement and pairs |
pub fn run(op: &str, input: &[u8], opts: &[u8]) -> Output {
    let _ = opts;
    match op {
        "roster" => op_roster(input),
        "solve" => with_json(input, |j| {
            let p = problem::from_json(j)?;
            Ok(Output { meta: solve_json(&p), data: Vec::new() })
        }),
        "check" => with_json(input, |j| {
            let p = problem::from_json(j.get("problem").ok_or("problem이 없어요")?)?;
            let arr = arrangement_from(j.get("result").ok_or("result가 없어요")?, &p)?;
            let mut m = String::from("{");
            checks_json(&mut m, &p, &arr);
            m.push('}');
            Ok(Output { meta: m, data: Vec::new() })
        }),
        "xlsx" => with_json(input, |j| {
            let p = problem::from_json(j.get("problem").ok_or("problem이 없어요")?)?;
            let arr = arrangement_from(j.get("result").ok_or("result가 없어요")?, &p)?;
            let desk = if j.get("desk").and_then(Json::as_str) == Some("bottom") { export::Desk::Bottom } else { export::Desk::Top };
            let title = title_of(j, &p);
            let data = export::xlsx(&p, &arr, desk, &title);
            let mut m = String::from("{\"filename\":");
            push_str(&mut m, &format!("{}.xlsx", file_stem(&title)));
            m.push_str(",\"mime\":\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet\"}");
            Ok(Output { meta: m, data })
        }),
        "record" => with_json(input, |j| {
            let pj = j.get("problem").ok_or("problem이 없어요")?;
            let p = problem::from_json(pj)?;
            let arr = arrangement_from(j.get("result").ok_or("result가 없어요")?, &p)?;
            let title = title_of(j, &p);
            let saved = j.get("saved").and_then(Json::as_str).unwrap_or("");
            let data = export::record(pj, &p, &arr, &title, saved);
            let mut m = String::from("{\"filename\":");
            push_str(&mut m, &format!("{}.seatplan.json", file_stem(&title)));
            m.push_str(",\"mime\":\"application/json\"}");
            Ok(Output { meta: m, data })
        }),
        "load" => match export::load(input) {
            Ok(l) => {
                let mut m = String::from("{\"title\":");
                push_str(&mut m, &l.title);
                m.push_str(",\"saved\":");
                push_str(&mut m, &l.saved);
                m.push_str(",\"mode\":");
                push_str(&mut m, &l.mode);
                m.push_str(",\"problem\":");
                json::write(&mut m, &l.problem);
                m.push_str(",\"result\":");
                json::write(&mut m, &l.result);
                m.push_str(",\"pairs\":");
                json::write(&mut m, &l.pairs);
                m.push('}');
                Output { meta: m, data: Vec::new() }
            }
            Err(e) => error(&e),
        },
        "version" => Output { meta: format!("{{\"seatplan\":\"{}\"}}", env!("CARGO_PKG_VERSION")), data: Vec::new() },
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

fn title_of(j: &Json, p: &Problem) -> String {
    match j.get("title").and_then(Json::as_str).map(str::trim) {
        Some(t) if !t.is_empty() => t.to_string(),
        _ => String::from(if p.mode == Mode::Seats { "자리 배치" } else { "모둠 편성" }),
    }
}

fn file_stem(title: &str) -> String {
    let s: String = title.chars().map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { '_' } else { c }).collect();
    let s = s.trim().trim_matches('.').to_string();
    if s.is_empty() { "자리 배치".into() } else { s.chars().take(80).collect() }
}

/// Read `{"seats": [[r, c], ...]}` or `{"groups": [g, ...]}`.
pub fn arrangement_from(j: &Json, p: &Problem) -> Result<Arrangement, String> {
    let mut a = Arrangement::default();
    match p.mode {
        Mode::Seats => {
            for s in j.get("seats").and_then(Json::as_arr).ok_or("result.seats가 없어요")? {
                let rc = s.as_arr().unwrap_or(&[]);
                match (rc.first().and_then(Json::as_usize), rc.get(1).and_then(Json::as_usize)) {
                    (Some(r), Some(c)) => a.seats.push((r, c)),
                    _ => return Err("result.seats: [줄, 칸]이 필요해요".into()),
                }
            }
        }
        Mode::Groups => {
            for g in j.get("groups").and_then(Json::as_arr).ok_or("result.groups가 없어요")? {
                a.groups.push(g.as_usize().ok_or("result.groups: 정수가 필요해요")?);
            }
        }
    }
    Ok(a)
}

fn origin_json(m: &mut String, p: &Problem, o: Origin) {
    match o {
        Origin::Rule(i) => {
            m.push_str(&format!("{{\"kind\":\"rule\",\"index\":{i},\"label\":"));
            push_str(m, &p.rule_label(&p.rules[i]));
        }
        Origin::Previous(i) => {
            m.push_str(&format!("{{\"kind\":\"previous\",\"index\":{i},\"label\":"));
            push_str(m, &p.previous_label(&p.previous[i]));
        }
        Origin::Fill => m.push_str("{\"kind\":\"fill\",\"label\":\"빈자리는 뒤쪽에\""),
    }
    m.push('}');
}

fn checks_json(m: &mut String, p: &Problem, arr: &Arrangement) -> bool {
    let r = check::check(p, arr);
    let ok = r.hard_ok(p);
    m.push_str(&format!("\"hard_ok\":{ok},\"structure\":["));
    for (i, s) in r.structure.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        push_str(m, s);
    }
    m.push_str("],\"checks\":[");
    for (i, it) in r.items.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        origin_json(m, p, it.origin);
        m.pop();
        m.push_str(&format!(",\"ok\":{}}}", it.ok));
    }
    m.push_str(&format!("],\"repeats\":{},\"balance\":{{", r.repeats));
    let mut first = true;
    for b in [&r.gender, &r.level].into_iter().flatten() {
        if !first {
            m.push(',');
        }
        first = false;
        m.push_str(&format!("\"{}\":{{\"good\":{},\"total\":{},\"counts\":[", b.attr, b.good, b.total));
        for (g, row) in b.counts.iter().enumerate() {
            if g > 0 {
                m.push(',');
            }
            m.push('[');
            for (k, (v, c)) in row.iter().enumerate() {
                if k > 0 {
                    m.push(',');
                }
                m.push('[');
                push_str(m, v);
                m.push_str(&format!(",{c}]"));
            }
            m.push(']');
        }
        m.push_str("]}");
    }
    m.push('}');
    ok
}

fn stats_json(m: &mut String, s: &Stats) {
    m.push_str(&format!(
        "\"stats\":{{\"vars\":{},\"clauses\":{},\"soft\":{},\"conflicts\":{},\"sat_calls\":{}}}",
        s.vars, s.clauses, s.soft, s.conflicts, s.sat_calls
    ));
}

/// Solve `p` and describe the answer as JSON (what the page shows).
pub fn solve_json(p: &Problem) -> String {
    let (answer, stats) = solve::solve(p);
    let mut m = String::from("{");
    match &answer {
        Answer::Placed { arrangement, optimal, cost, lower_bound } => {
            let mut body = String::new();
            let ok = checks_json(&mut body, p, arrangement);
            if ok {
                m.push_str("\"status\":\"placed\",");
            } else {
                // never show an arrangement that breaks a rule as if it kept them
                m.push_str("\"status\":\"error\",\"error\":\"검사기가 규칙을 어긴 배치를 찾아 내보내지 않았어요\",");
            }
            match p.mode {
                Mode::Seats => {
                    m.push_str("\"seats\":[");
                    for (i, s) in arrangement.seats.iter().enumerate() {
                        if i > 0 {
                            m.push(',');
                        }
                        m.push_str(&format!("[{},{}]", s.0, s.1));
                    }
                    m.push_str("],");
                }
                Mode::Groups => {
                    m.push_str("\"groups\":[");
                    for (i, g) in arrangement.groups.iter().enumerate() {
                        if i > 0 {
                            m.push(',');
                        }
                        m.push_str(&g.to_string());
                    }
                    m.push_str("],");
                }
            }
            let opt = match optimal {
                Some(true) => "true",
                Some(false) => "false",
                None => "null",
            };
            m.push_str(&format!("\"optimal\":{opt},\"cost\":{cost},\"lower_bound\":{lower_bound},"));
            m.push_str(&body);
            m.push(',');
        }
        Answer::Conflict { rules, reason, minimal, proof } => {
            m.push_str("\"status\":\"conflict\",\"conflict\":{\"rules\":[");
            for (i, o) in rules.iter().enumerate() {
                if i > 0 {
                    m.push(',');
                }
                origin_json(&mut m, p, *o);
            }
            m.push_str("],\"reason\":");
            match reason {
                Some(r) => push_str(&mut m, r),
                None => m.push_str("null"),
            }
            m.push_str(&format!(",\"minimal\":{minimal},\"proof\":"));
            match proof {
                Some(pr) => m.push_str(&format!("{{\"verified\":{},\"lemmas\":{},\"bytes\":{}}}", pr.verified, pr.lemmas, pr.bytes)),
                None => m.push_str("null"),
            }
            m.push_str("},");
        }
        Answer::Unknown => m.push_str("\"status\":\"unknown\","),
    }
    m.push_str(&format!("\"mode\":\"{}\",\"seed\":{},\"effort\":{},", p.mode.name(), p.seed, p.effort));
    m.push_str("\"group_sizes\":[");
    for (i, s) in p.group_sizes.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        m.push_str(&s.to_string());
    }
    m.push_str("],\"warnings\":[");
    for (i, w) in p.warnings.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        push_str(&mut m, w);
    }
    m.push_str("],");
    stats_json(&mut m, &stats);
    m.push('}');
    m
}

fn op_roster(input: &[u8]) -> Output {
    match roster::read(input) {
        Ok(r) => {
            let mut m = String::from("{\"students\":[");
            for (i, s) in r.students.iter().enumerate() {
                if i > 0 {
                    m.push(',');
                }
                m.push_str("{\"name\":");
                push_str(&mut m, &s.name);
                m.push_str(",\"number\":");
                push_str(&mut m, &s.number);
                m.push_str(",\"gender\":");
                push_str(&mut m, &s.gender);
                m.push_str(",\"level\":");
                push_str(&mut m, &s.level);
                m.push('}');
            }
            m.push_str("],\"format\":");
            push_str(&mut m, r.format);
            m.push_str(",\"sheet\":");
            push_str(&mut m, &r.sheet);
            m.push_str(&format!(",\"header\":{},\"columns\":{{", r.header));
            for (i, (role, h)) in r.columns.iter().enumerate() {
                if i > 0 {
                    m.push(',');
                }
                push_str(&mut m, role);
                m.push(':');
                push_str(&mut m, h);
            }
            m.push_str("},\"warnings\":[");
            for (i, w) in r.warnings.iter().enumerate() {
                if i > 0 {
                    m.push(',');
                }
                push_str(&mut m, w);
            }
            m.push_str("]}");
            Output { meta: m, data: Vec::new() }
        }
        Err(e) => error(&e),
    }
}
