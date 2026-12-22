//! `proctor`: exam proctoring timetables from the command line (the same engine as the
//! offline web page).
use std::process::ExitCode;

use proctor::json::{self, Json};

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "proctor - 시험 감독 배정: exam proctoring timetables that keep every rule

usage:
  proctor solve PROBLEM.json [--seed N] [--effort N] [--polls N] [--json] [FILES]
  proctor solve PROBLEM.json --from PREVIOUS.json [--was OLD.json] [--json] [FILES]
  proctor check PROBLEM.json DUTIES.json [FILES]
  proctor swap PROBLEM.json DUTIES.json --duty N
  proctor read FILE [--kind timetable|teachers|rooms|uses|parents]
  proctor template OUT.xlsx

PROBLEM.json is the exam (crates/proctor/README.md):
  {\"exams\": [{\"day\": \"2026-12-15\", \"period\": 1, \"grade\": 1, \"subject\": \"국어\"}, ...],
   \"rooms\": [{\"name\": \"1-1\", \"grade\": 1, \"chief\": 1, \"assistant\": 0}, ...],
   \"halls\": [{\"name\": \"1층 복도\", \"grades\": [1], \"count\": 1}],
   \"teachers\": [{\"name\": \"김하늘\", \"subjects\": [\"국어\"], \"homeroom\": \"1-1\",
                 \"reduce\": 50, \"off\": [\"12/16\", \"12/15 3교시\"], \"prior\": 3}, ...],
   \"parents\": [{\"name\": \"김민지\", \"child\": \"1-3\", \"available\": \"12/15 1,2교시\", \"duties\": 1}],
   \"rules\": {\"own_subject\": \"slot\", \"homeroom\": true, \"max_per_day\": 2, \"max_consecutive\": 2}}
A room of a seating (students away from their own classrooms) is used period by period
instead: {\"name\": \"2-1\", \"uses\": [{\"day\": \"2026-12-15\", \"period\": 1, \"chief\": 1,
\"assistant\": 1, \"subjects\": [\"국어\"], \"classes\": [\"1-3\", \"1-4\"]}, ...]}: the own-subject
rule by grade then keeps a teacher from the rooms sitting their subject, the homeroom rule
from the rooms where their class sits.
Parents (학부모 감독, optional) take 부감독 posts only, never in a room where their child's
class sits, as many as \"duties\" in the periods they are \"available\" (either may be left
out: any period, or every period they come); they are numbered after the teachers.
\"prior\" (지난 감독, optional) counts a teacher's duties in earlier exams this year (3,
\"2번\", \"1+2\"; a blank is the others' average): the shares then even out the year's
totals, so whoever did more before takes fewer now.
solve prints each teacher's duties and every rule checked, or the rules that cannot hold
together (exit 0 assigned, 1 clash, 3 out of time). DUTIES.json is solve --json output
(or any {\"duties\": [{\"slot\": 0, \"place\": 3, \"role\": \"chief\", \"teacher\": 5}, ...]});
check exits 0 when every rule holds.
swap (맞바꾸기 찾기) lists who could take duty N (from 0, in DUTIES.json's order) off its
holder's hands, leaving them free in that period, with every rule kept: someone free then
covers it, or takes it and hands back one of their own duties (\u{2194}), the fairest first.
--from changes the timetable PREVIOUS.json as little as possible (바뀐 곳만 고치기: after the
rota went out, a teacher is away or leaves the list): the fewest places changed first, then
the fairest shares; it prints the posts that changed hands. PREVIOUS.json is a work file
saved by the page ({\"problem\": .., \"duties\": ..}: matched by day, period, room and
name) or duties as solve --json writes them, numbered as in PROBLEM.json (--was OLD.json,
the problem those duties were made for, matches them by name instead).
FILES are written for the duties found or given:
  --xlsx OUT.xlsx    the two sheets to print (by teacher, by room; with --from a third,
                     the posts that changed hands)
  --ics OUT          every teacher's calendar in a .zip, or one teacher's .ics with --teacher N
  --title T          the title on the sheets and the calendar entries
  --stamp S          DTSTAMP of the calendar entries (default 20260101T000000Z)
read prints what a workbook, CSV or pasted table holds;
template writes the blank workbook to fill in.

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: solve 0 assigned, 1 the rules clash, 3 out of time; check 0 every rule
holds, 1 not; swap 0 a way found, 1 none; 2 usage or input error";

/// Long options any command accepts; anything else starting with `--` is a usage error.
/// Those in [`VALUED`] take a value.
const KNOWN: &[&str] = &["--seed", "--effort", "--polls", "--json", "--xlsx", "--ics", "--title", "--kind", "--teacher", "--stamp", "--from", "--was", "--duty"];

/// Options that take a value: the next argument, or `--name=value`.
const VALUED: &[&str] = &["--seed", "--effort", "--polls", "--xlsx", "--ics", "--title", "--kind", "--teacher", "--stamp", "--from", "--was", "--duty"];

/// The options given (with their values) and the operands.
fn args() -> (Vec<(String, Option<String>)>, Vec<String>) {
    let (mut flags, mut ops) = (Vec::new(), Vec::new());
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        if a == "--" {
            ops.extend(it.by_ref());
            break;
        }
        let (name, inline) = match a.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n.to_string(), Some(v.to_string())),
            _ => (a.clone(), None),
        };
        if VALUED.contains(&name.as_str()) {
            let v = inline.or_else(|| it.next()).unwrap_or_else(|| cli::usage_error(format_args!("{name} needs a value")));
            flags.push((name, Some(v)));
        } else if KNOWN.contains(&name.as_str()) {
            if inline.is_some() {
                cli::usage_error(format_args!("{name} takes no value"));
            }
            flags.push((name, None));
        } else {
            cli::reject_option(&a);
            ops.push(a);
        }
    }
    (flags, ops)
}

fn read(path: &str) -> Result<Vec<u8>, String> {
    if path == "-" {
        use std::io::Read;
        let mut v = Vec::new();
        std::io::stdin().read_to_end(&mut v).map_err(|e| e.to_string())?;
        return Ok(v);
    }
    std::fs::read(path).map_err(|e| format!("{path}: {e}"))
}

fn meta(o: &proctor::Output) -> Result<Json, String> {
    let j = json::parse(&o.meta)?;
    if let Some(e) = j.get("error").and_then(Json::as_str) {
        return Err(e.to_string());
    }
    Ok(j)
}

fn set(j: &mut Json, k: &str, v: Json) {
    if let Json::Obj(o) = j {
        o.retain(|(a, _)| a != k);
        o.push((k.to_string(), v));
    }
}

fn report(res: &Json) -> String {
    let mut out = String::new();
    let ok = res.get("ok").and_then(Json::as_bool) == Some(true);
    if ok {
        out.push_str("  ✓ 모든 규칙을 지켜요(독립 검사기)\n");
    }
    for v in res.get("violations").and_then(Json::as_arr).unwrap_or(&[]) {
        out.push_str(&format!("  ✗ {}\n", v.get("text").and_then(Json::as_str).unwrap_or("")));
    }
    out
}

fn table(problem: &Json, res: &Json) -> Result<String, String> {
    let mut text = String::new();
    json::write(&mut text, problem);
    let p = proctor::problem::from_json(problem)?;
    let duties = proctor::duties_from(res.get("duties").unwrap_or(&Json::Arr(Vec::new())), &p)?;
    let r = proctor::check::check(&p, &duties);
    let mut out = String::new();
    // a parent proctor (학부모 감독) is marked as on the sheets
    let shown: Vec<String> = p.teachers.iter().map(|t| if t.parent { format!("{}(학부모)", t.name) } else { t.name.clone() }).collect();
    let width = shown.iter().map(|n| n.chars().count()).max().unwrap_or(2);
    // with 지난 감독 the year's total too (a blank counted as the others' average)
    let prior = p.has_prior().then(|| proctor::model::priors(&p));
    for (t, name) in shown.iter().enumerate() {
        let mine: Vec<String> = duties.iter().filter(|d| d.teacher == t).map(|d| format!("{} {}", p.slot_label(d.slot), proctor::duty_cell(&p, d))).collect();
        let pad = " ".repeat(width.saturating_sub(name.chars().count()));
        let year = match &prior {
            Some(pr) if !p.teachers[t].parent => format!(" (누적 {})", proctor::fmt_f(pr[t] + r.tally[t].count as f64)),
            _ => String::new(),
        };
        out.push_str(&format!("{name}{pad} {:>2}번{year}  {}\n", r.tally[t].count, mine.join(" · ")));
    }
    Ok(out)
}

/// The timetable to change as little as possible (--from), as the problem's `from`: a work
/// file as it is, else its duties, matched by name to OLD.json's when --was gives it.
fn previous(path: &str, was: Option<&str>) -> Result<Json, String> {
    let text = String::from_utf8(read(path)?).map_err(|_| format!("{path}: not UTF-8"))?;
    let prev = json::parse(&text).map_err(|e| format!("{path}: {e}"))?;
    if prev.get("problem").is_some() && prev.get("duties").is_some() && was.is_none() {
        return Ok(prev);
    }
    let duties = prev.get("duties").cloned().unwrap_or(prev);
    if !matches!(duties, Json::Arr(_)) {
        return Err(format!("{path}: no duties (a work file, solve --json output or a list of duties)"));
    }
    Ok(match was {
        Some(w) => {
            let old = json::parse(&String::from_utf8(read(w)?).map_err(|_| format!("{w}: not UTF-8"))?).map_err(|e| format!("{w}: {e}"))?;
            Json::Obj(vec![("problem".into(), old), ("duties".into(), duties)])
        }
        None => duties,
    })
}

/// 맞바꾸기 찾기: the ways to take duty `k` off its holder's hands, a line each.
fn offers(problem: &Json, duties: &Json, k: usize) -> Result<(String, bool), String> {
    let p = proctor::problem::from_json(problem)?;
    let duties = proctor::duties_from(duties, &p)?;
    let d = *duties.get(k).ok_or_else(|| format!("--duty {k}: there are {} duties (from 0)", duties.len()))?;
    let tally = proctor::check::check(&p, &duties).tally;
    let name = |t: usize| if p.teachers[t].parent { format!("{}(학부모)", p.teachers[t].name) } else { p.teachers[t].name.clone() };
    let fair = |delta: i64| match delta.signum() {
        -1 => ", 더 고르게",
        1 => ", 덜 고르게",
        _ => "",
    };
    let list = proctor::swap::offers(&p, &duties, k);
    let mut out = format!("{} {} {}: ", p.slot_label(d.slot), proctor::duty_cell(&p, &d), name(d.teacher));
    if list.is_empty() {
        out.push_str("규칙을 모두 지키며 맡길 수 있는 선생님이 없어요\n");
        return Ok((out, false));
    }
    out.push_str(&format!("바꿀 수 있는 방법 {}가지 (고르게 나뉜 것부터)\n", list.len()));
    for o in &list {
        let b = name(o.teacher);
        match o.back {
            Some(e) => {
                let e = duties[e];
                out.push_str(&format!("  {b} \u{2194} {} {} (맞바꾸기{})\n", p.slot_label(e.slot), proctor::duty_cell(&p, &e), fair(o.delta)));
            }
            None => {
                let (x, y) = (tally[o.teacher].count, tally[d.teacher].count);
                out.push_str(&format!("  {b} 대신 맡기 ({b} {x}\u{2192}{}번, {} {y}\u{2192}{}번{})\n", x + 1, name(d.teacher), y - 1, fair(o.delta)));
            }
        }
    }
    Ok((out, true))
}

/// The posts that changed hands (바뀐 곳만 고치기), a line each.
fn changes(problem: &Json, res: &Json) -> Result<String, String> {
    let p = proctor::problem::from_json(problem)?;
    let duties = proctor::duties_from(res.get("duties").unwrap_or(&Json::Arr(Vec::new())), &p)?;
    let rows = proctor::change_rows(&p, &duties);
    if rows.is_empty() {
        return Ok("  · 지난 배정에서 바뀐 곳이 없어요\n".into());
    }
    let mut people: Vec<&str> = rows.iter().flat_map(|r| [r[2].as_str(), r[3].as_str()]).filter(|n| *n != "-").collect();
    people.sort_unstable();
    people.dedup();
    let mut out = format!("지난 배정에서 바뀐 감독 {}자리(알릴 사람 {}명):\n", rows.len(), people.len());
    for [when, place, before, after] in &rows {
        out.push_str(&format!("  {when} {place}: {before} → {after}\n"));
    }
    Ok(out)
}

/// The Excel workbook and the calendar files asked for with --xlsx and --ics.
fn write_files(flag: &dyn Fn(&str) -> Option<String>, ptext: &str, problem: &Json, duties: &Json) -> Result<(), String> {
    let title = flag("--title").or_else(|| problem.get("title").and_then(Json::as_str).map(str::to_string)).unwrap_or_default();
    let mut body = format!("{{\"problem\":{ptext},\"duties\":");
    json::write(&mut body, duties);
    body.push_str(",\"title\":");
    json::push_str(&mut body, &title);
    if let Some(s) = flag("--stamp") {
        body.push_str(",\"stamp\":");
        json::push_str(&mut body, &s);
    }
    if let Some(t) = flag("--teacher") {
        let t: usize = t.parse().map_err(|_| "--teacher: a number (the row in the teacher list, from 0)")?;
        body.push_str(&format!(",\"teacher\":{t}"));
    }
    body.push('}');
    for (op, f) in [("xlsx", "--xlsx"), ("ics", "--ics")] {
        if let Some(out) = flag(f) {
            let o = proctor::run(op, body.as_bytes(), b"");
            meta(&o)?;
            std::fs::write(&out, &o.data).map_err(|e| format!("{out}: {e}"))?;
            eprintln!("wrote {out} ({} bytes)", o.data.len());
        }
    }
    Ok(())
}

fn run() -> Result<u8, String> {
    let (flags, pos) = args();
    let flag = |k: &str| flags.iter().rev().find(|(a, _)| a == k).and_then(|(_, v)| v.clone());
    let has = |k: &str| flags.iter().any(|(a, _)| a == k);
    let Some(cmd) = pos.first().cloned() else { cli::usage_error("a command is needed (solve, check, swap, read, template)") };
    let pos = &pos[1..];
    match cmd.as_str() {
        "solve" => {
            let path = pos.first().ok_or("solve needs PROBLEM.json")?;
            let text = String::from_utf8(read(path)?).map_err(|_| "PROBLEM.json is not UTF-8")?;
            let mut problem = json::parse(&text)?;
            for (k, f) in [("seed", "--seed"), ("effort", "--effort"), ("polls", "--polls")] {
                if let Some(s) = flag(f) {
                    set(&mut problem, k, Json::Num(s.parse::<f64>().map_err(|_| format!("{f}: a number"))?));
                }
            }
            if let Some(f) = flag("--from") {
                set(&mut problem, "from", previous(&f, flag("--was").as_deref())?);
            } else if has("--was") {
                return Err("--was goes with --from".into());
            }
            let mut ptext = String::new();
            json::write(&mut ptext, &problem);
            let out = proctor::run("solve", ptext.as_bytes(), b"");
            let res = meta(&out)?;
            let status = res.get("status").and_then(Json::as_str).unwrap_or("");
            if has("--json") {
                let mut found = Vec::new();
                if status == "conflict" {
                    let c = res.get("conflict").cloned().unwrap_or(Json::Null);
                    let labels: Vec<&str> = c.get("rules").and_then(Json::as_arr).unwrap_or(&[]).iter().filter_map(|r| r.get("label").and_then(Json::as_str)).collect();
                    let mut msg = format!("이 조건들은 함께 지킬 수 없어요: {}", labels.join(", "));
                    if let Some(r) = c.get("reason").and_then(Json::as_str) {
                        msg = format!("{msg} ({r})");
                    }
                    found.push(cli::finding_json("proctor/rules-clash", "high", &msg));
                } else if status == "unknown" {
                    found.push(cli::finding_json("proctor/out-of-time", "medium", "정한 작업량 안에 배정을 찾지 못했어요"));
                }
                println!("{}", cli::json_line(path, status == "assigned", &found, &out.meta));
            }
            for w in res.get("warnings").and_then(Json::as_arr).unwrap_or(&[]) {
                eprintln!("note: {}", w.as_str().unwrap_or(""));
            }
            match status {
                "assigned" => {
                    if !has("--json") {
                        print!("{}", table(&problem, &res)?);
                        print!("{}", report(&res));
                        if res.get("changes").is_some() {
                            print!("{}", changes(&problem, &res)?);
                        }
                        if res.get("optimal").and_then(Json::as_bool) == Some(false) {
                            println!("  · 정한 작업량 안에서 찾은 가장 고른 배정이에요(--polls를 늘리면 더 찾아요)");
                        }
                    }
                    write_files(&flag, &ptext, &problem, res.get("duties").unwrap_or(&Json::Arr(Vec::new())))?;
                    Ok(0)
                }
                "conflict" => {
                    if !has("--json") {
                        let c = res.get("conflict").cloned().unwrap_or(Json::Null);
                        println!("이 조건들은 함께 지킬 수 없어요:");
                        if let Some(r) = c.get("reason").and_then(Json::as_str) {
                            println!("  {r}");
                        }
                        for r in c.get("rules").and_then(Json::as_arr).unwrap_or(&[]) {
                            println!("  - {}", r.get("label").and_then(Json::as_str).unwrap_or(""));
                        }
                        if let Some(p) = c.get("proof").filter(|p| !matches!(p, Json::Null)) {
                            println!(
                                "  (DRAT 증명 {}개 단계, 검사 {})",
                                p.get("lemmas").and_then(Json::as_usize).unwrap_or(0),
                                if p.get("verified").and_then(Json::as_bool) == Some(true) { "통과" } else { "실패" }
                            );
                        }
                    }
                    Ok(1)
                }
                "unknown" => {
                    if !has("--json") {
                        println!("정한 작업량 안에 배정을 찾지 못했어요(--effort를 늘려 보세요)");
                    }
                    Ok(3)
                }
                _ => Err(res.get("error").and_then(Json::as_str).unwrap_or("unexpected answer").to_string()),
            }
        }
        "check" => {
            let (Some(pp), Some(dp)) = (pos.first(), pos.get(1)) else { return Err("check needs PROBLEM.json DUTIES.json".into()) };
            let p = String::from_utf8(read(pp)?).map_err(|_| "not UTF-8")?;
            let d = String::from_utf8(read(dp)?).map_err(|_| "not UTF-8")?;
            let dj = json::parse(&d)?;
            let mut duties = String::new();
            json::write(&mut duties, dj.get("duties").unwrap_or(&dj));
            let body = format!("{{\"problem\":{p},\"duties\":{duties}}}");
            let res = meta(&proctor::run("check", body.as_bytes(), b""))?;
            print!("{}", report(&res));
            write_files(&flag, &p, &json::parse(&p)?, dj.get("duties").unwrap_or(&dj))?;
            Ok(if res.get("ok").and_then(Json::as_bool) == Some(true) { 0 } else { 1 })
        }
        "swap" => {
            let (Some(pp), Some(dp)) = (pos.first(), pos.get(1)) else { return Err("swap needs PROBLEM.json DUTIES.json --duty N".into()) };
            let k: usize = flag("--duty").ok_or("swap needs --duty N (the duty, from 0)")?.parse().map_err(|_| "--duty: a number (the duty, from 0)")?;
            let problem = json::parse(&String::from_utf8(read(pp)?).map_err(|_| format!("{pp}: not UTF-8"))?).map_err(|e| format!("{pp}: {e}"))?;
            let dj = json::parse(&String::from_utf8(read(dp)?).map_err(|_| format!("{dp}: not UTF-8"))?).map_err(|e| format!("{dp}: {e}"))?;
            let (text, any) = offers(&problem, dj.get("duties").unwrap_or(&dj), k)?;
            print!("{text}");
            Ok(if any { 0 } else { 1 })
        }
        "read" => {
            let path = pos.first().ok_or("read needs FILE")?;
            let opts = match flag("--kind") {
                Some(k) => format!("{{\"kind\":\"{}\"}}", k.replace('"', "")),
                None => String::from("{}"),
            };
            let o = proctor::run("read", &read(path)?, opts.as_bytes());
            meta(&o)?;
            println!("{}", o.meta);
            Ok(0)
        }
        "template" => {
            let path = pos.first().ok_or("template needs OUT.xlsx")?;
            let o = proctor::run("template", b"", b"");
            std::fs::write(path, &o.data).map_err(|e| format!("{path}: {e}"))?;
            eprintln!("wrote {path} ({} bytes)", o.data.len());
            Ok(0)
        }
        c => cli::usage_error(format_args!("unknown command '{c}'")),
    }
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    match run() {
        Ok(c) => ExitCode::from(c),
        Err(e) => {
            eprintln!("proctor: {e}");
            ExitCode::from(2)
        }
    }
}
