//! `panelassign`: panel and time-slot assignment from the command line (the same engine
//! as the offline web page).
use std::process::ExitCode;

use panelassign::json::{self, Json};
use panelassign::{alloc, export, panel, slots, table};

#[path = "cli_std.rs"]
mod cli;

/// `println!` that stops quietly when the reader goes away (`| head`).
macro_rules! out {
    () => {{ use std::io::Write; let _ = writeln!(std::io::stdout()); }};
    ($($a:tt)*) => {{ use std::io::Write; let _ = writeln!(std::io::stdout(), $($a)*); }};
}

const USAGE: &str = "panelassign - 면접·심사 위원 배정, 면접·상담 시간 배정

usage:
  panelassign panel APPLICANTS REVIEWERS [-r N] [--conflicts FILE] [--neighbors FILE]
                    [--no-same-org] [--policy fit-first|score] [--title T]
                    [--xlsx OUT.xlsx] [--hwpx OUT.hwpx] [--json]
  panelassign slots REQUESTS [TIMES] [--cap N] [--format auto|ranked|checkbox]
                    [--policy min-unassigned|rank-maximal] [--notice TEMPLATE]
                    [--title T] [--xlsx OUT.xlsx] [--json]
  panelassign read FILE

Tables are .xlsx, CSV/TSV (UTF-8 or CP949) or text, '-' for standard input.
panel: APPLICANTS has 번호, 소속, 분야 columns; REVIEWERS has 이름, 소속, 분야1..3, 정원
  (a blank 정원 shares the seats left evenly); --conflicts lists 지원자 번호 + 위원 이름
  pairs to exclude; --neighbors lists a field and its neighbouring fields per row.
  Every applicant gets -r (default 3) different reviewers: no reviewer of the same
  소속 (unless --no-same-org) or listed in --conflicts, quotas kept; fewest empty seats,
  then fewest score-0 assignments (fit-first, the default), then the largest score
  total (3 main field, 2 other field, 1 neighbouring field), then even loads.
slots: REQUESTS has 이름 and 1지망, 2지망, ... columns, or one column listing every
  suitable time (Google Forms checkbox answers); TIMES has 시간, 정원 (default --cap 1;
  without TIMES the times named in REQUESTS are used). --notice fills {이름} and {시간}.
Each answer comes with its optimality certificate, checked before it is printed.
read prints the rows a table file holds (tab-separated).

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 every seat filled (every person has a time), 1 some left empty,
2 usage or input error";

/// Options that take a value.
const VALUED: &[&str] = &["-r", "--per", "--conflicts", "--neighbors", "--policy", "--title", "--xlsx", "--hwpx", "--cap", "--format", "--notice"];
/// Options without a value.
const SWITCHES: &[&str] = &["--no-same-org", "--json"];

struct Args {
    pos: Vec<String>,
    opts: Vec<(String, String)>,
    switches: Vec<String>,
}

impl Args {
    fn get(&self, k: &str) -> Option<&str> {
        self.opts.iter().rev().find(|(a, _)| a == k).map(|(_, v)| v.as_str())
    }
    fn has(&self, k: &str) -> bool {
        self.switches.iter().any(|s| s == k)
    }
}

fn parse_args() -> Args {
    let mut a = Args { pos: Vec::new(), opts: Vec::new(), switches: Vec::new() };
    let mut it = std::env::args().skip(1);
    let mut rest = false;
    while let Some(x) = it.next() {
        if rest || x == "-" || !x.starts_with('-') {
            a.pos.push(x);
        } else if x == "--" {
            rest = true;
        } else if VALUED.contains(&x.as_str()) {
            match it.next() {
                Some(v) => a.opts.push((if x == "--per" { "-r".into() } else { x }, v)),
                None => cli::usage_error(format_args!("option '{x}' needs a value")),
            }
        } else if SWITCHES.contains(&x.as_str()) {
            a.switches.push(x);
        } else {
            cli::usage_error(format_args!("unknown option '{x}'"));
        }
    }
    a
}

fn read_file(path: &str) -> Result<Vec<u8>, String> {
    if path == "-" {
        use std::io::Read;
        let mut v = Vec::new();
        std::io::stdin().read_to_end(&mut v).map_err(|e| e.to_string())?;
        return Ok(v);
    }
    std::fs::read(path).map_err(|e| format!("{path}: {e}"))
}

fn rows(path: &str) -> Result<Vec<Vec<String>>, String> {
    let t = table::read(&read_file(path)?).map_err(|e| format!("{path}: {e}"))?;
    for w in &t.warnings {
        eprintln!("panelassign: {path}: {w}");
    }
    Ok(t.rows)
}

fn write_out(path: &str, data: &[u8]) -> Result<(), String> {
    std::fs::write(path, data).map_err(|e| format!("{path}: {e}"))
}

/// The page's answer JSON without its `ok` (the JSON line has its own), with `verified`.
fn report_without_ok(meta: &str, verified: bool) -> String {
    let mut j = json::parse(meta).unwrap_or(Json::Obj(Vec::new()));
    if let Json::Obj(o) = &mut j {
        o.retain(|(k, _)| k != "ok");
        o.push(("verified".into(), Json::Bool(verified)));
    }
    let mut s = String::new();
    json::write(&mut s, &j);
    s
}

fn check(inst: &alloc::Instance, sol: &alloc::Solution) -> Result<(), String> {
    alloc::verify(inst, &sol.assign, &sol.missing, &sol.potentials).map_err(|w| format!("certificate refused: {}", w.0))
}

fn cmd_panel(a: &Args) -> Result<u8, String> {
    if a.pos.len() != 3 {
        cli::usage_error("panel needs APPLICANTS and REVIEWERS");
    }
    let per = match a.get("-r") {
        None => 3,
        Some(s) => s.parse::<u32>().ok().filter(|&x| x >= 1).unwrap_or_else(|| cli::usage_error(format_args!("-r needs a whole number, not '{s}'"))),
    };
    let policy = match a.get("--policy").unwrap_or("fit-first") {
        "fit-first" => panel::Policy::FitFirst,
        "score" => panel::Policy::ScoreOnly,
        x => cli::usage_error(format_args!("unknown policy '{x}' (fit-first, score)")),
    };
    let input = panel::Input {
        applicants: rows(&a.pos[1])?,
        reviewers: rows(&a.pos[2])?,
        conflicts: a.get("--conflicts").map(rows).transpose()?.unwrap_or_default(),
        neighbors: a.get("--neighbors").map(rows).transpose()?.unwrap_or_default(),
        per,
        same_org: !a.has("--no-same-org"),
        policy,
    };
    let p = panel::read(&input)?;
    let ans = panel::solve(&p)?;
    check(&ans.inst, &ans.sol)?;
    let title = a.get("--title").unwrap_or("위원 배정 결과");
    if let Some(out) = a.get("--xlsx") {
        write_out(out, &export::panel_xlsx(&p, &ans, title))?;
    }
    if let Some(out) = a.get("--hwpx") {
        write_out(out, &export::panel_hwpx(&p, &ans, &format!("{title} - 위원별 심사 명단")))?;
    }
    let ok = ans.unfilled.is_empty();
    if a.has("--json") {
        let mut findings: Vec<String> = ans
            .unfilled
            .iter()
            .map(|u| {
                let ap = &p.applicants[u.i];
                cli::finding_with(
                    "panelassign/unfilled",
                    "high",
                    &format!("지원자 {}: {}자리 비어 있어요 ({})", ap.id, u.missing, panel::reason_words(u, p.per)),
                    &format!("\"applicant\":{},\"row\":{}", cli::json_str(&ap.id), ap.row),
                )
            })
            .collect();
        findings.extend(p.notes.iter().map(|n| cli::finding_json("panelassign/note", "low", n)));
        let inputs: Vec<String> = a.pos[1..].to_vec();
        out!("{}", cli::json_line_all(&inputs, ok, &findings, &report_without_ok(&panel::answer_json(&p, &ans), true)));
        return Ok(u8::from(!ok));
    }
    let s = &ans.stats;
    let g = &ans.greedy;
    let lo = s.loads.iter().min().copied().unwrap_or(0);
    let hi = s.loads.iter().max().copied().unwrap_or(0);
    out!("위원 배정: 지원자 {}명, 위원 {}명, {}명씩", p.applicants.len(), p.reviewers.len(), p.per);
    out!("  못 채운 자리 {}", s.missing);
    if p.fields_used {
        out!(
            "  분야 안 맞는 배정 {} · 점수 합 {} (3점 {}, 2점 {}, 1점 {})",
            s.by_score[0], s.score_sum, s.by_score[3], s.by_score[2], s.by_score[1]
        );
    }
    out!("  위원 부담 {lo}~{hi}건");
    out!("  앞에서부터 고르기였다면: 못 채운 자리 {}, 분야 안 맞는 배정 {}, 점수 합 {}", g.missing, g.by_score[0], g.score_sum);
    out!("  증명서 확인: 같은 규칙에서 가장 좋은 배정");
    for u in &ans.unfilled {
        let ap = &p.applicants[u.i];
        out!("  ! 지원자 {} ({}번째 줄): {}자리 비어 있음 - {}", ap.id, ap.row, u.missing, panel::reason_words(u, p.per));
    }
    for n in &p.notes {
        out!("  · {n}");
    }
    out!();
    for (i, ap) in p.applicants.iter().enumerate() {
        let names: Vec<String> = ans.sol.assign[i].iter().map(|&j| format!("{}({})", p.reviewers[j as usize].name, p.score[i][j as usize])).collect();
        out!("{}\t{}", ap.id, names.join(", "));
    }
    Ok(u8::from(!ok))
}

fn cmd_slots(a: &Args) -> Result<u8, String> {
    if !(2..=3).contains(&a.pos.len()) {
        cli::usage_error("slots needs REQUESTS and optionally TIMES");
    }
    let cap = match a.get("--cap") {
        None => 1,
        Some(s) => s.parse::<u32>().unwrap_or_else(|_| cli::usage_error(format_args!("--cap needs a whole number, not '{s}'"))),
    };
    let input = slots::Input {
        requests: rows(&a.pos[1])?,
        slots: a.pos.get(2).map(|p| rows(p)).transpose()?.unwrap_or_default(),
        default_cap: cap,
        format: match a.get("--format").unwrap_or("auto") {
            "auto" => slots::Format::Auto,
            "ranked" => slots::Format::Ranked,
            "checkbox" => slots::Format::Checkbox,
            x => cli::usage_error(format_args!("unknown format '{x}' (auto, ranked, checkbox)")),
        },
        policy: match a.get("--policy").unwrap_or("min-unassigned") {
            "min-unassigned" => slots::Policy::MinUnassigned,
            "rank-maximal" => slots::Policy::RankMaximal,
            x => cli::usage_error(format_args!("unknown policy '{x}' (min-unassigned, rank-maximal)")),
        },
    };
    let p = slots::read(&input)?;
    let ans = slots::solve(&p)?;
    check(&ans.inst, &ans.sol)?;
    let notice = a.get("--notice").unwrap_or(slots::DEFAULT_NOTICE);
    let title = a.get("--title").unwrap_or("시간 배정 결과");
    if let Some(out) = a.get("--xlsx") {
        write_out(out, &export::slots_xlsx(&p, &ans, title, notice))?;
    }
    let (by, none) = slots::tally(&p, &ans.assign);
    let ok = none == 0;
    if a.has("--json") {
        let mut findings: Vec<String> = (0..p.names.len())
            .filter(|&i| ans.assign[i].is_none())
            .map(|i| {
                cli::finding_with(
                    "panelassign/unassigned",
                    "high",
                    &format!("{}: {}", p.names[i], slots::unassigned_reason(&p, i)),
                    &format!("\"name\":{},\"row\":{}", cli::json_str(&p.names[i]), p.rows[i]),
                )
            })
            .collect();
        findings.extend(p.notes.iter().map(|n| cli::finding_json("panelassign/note", "low", n)));
        let inputs: Vec<String> = a.pos[1..].to_vec();
        out!("{}", cli::json_line_all(&inputs, ok, &findings, &report_without_ok(&slots::answer_json(&p, &ans, notice), true)));
        return Ok(u8::from(!ok));
    }
    let (fby, fnone) = slots::tally(&p, &ans.first_come);
    let form = if p.format == slots::Format::Checkbox { "가능한 시간 모두 고르기" } else { "지망 순서" };
    out!(
        "시간 배정: 신청 {}명, 시간 {}칸(정원 합 {}), {form} 형식",
        p.names.len(),
        p.slots.len(),
        p.caps.iter().map(|&c| c as u64).sum::<u64>()
    );
    out!("  배정 못 받은 사람 {none}");
    if p.format != slots::Format::Checkbox {
        let ranks: Vec<String> = by.iter().enumerate().map(|(k, c)| format!("{}지망 {c}", k + 1)).collect();
        out!("  {}", ranks.join(", "));
    }
    let f1 = if p.format == slots::Format::Checkbox { String::new() } else { format!(", 1지망 {}", fby.first().copied().unwrap_or(0)) };
    out!("  먼저 낸 순서대로였다면: 배정 못 받은 사람 {fnone}{f1}");
    out!("  증명서 확인: 같은 규칙에서 가장 좋은 배정");
    for n in &p.notes {
        out!("  · {n}");
    }
    out!();
    for (i, name) in p.names.iter().enumerate() {
        match ans.assign[i] {
            Some(s) => out!("{name}\t{}", slots::notice(notice, name, &p.slots[s as usize])),
            None => out!("{name}\t(배정 못 받음: {})", slots::unassigned_reason(&p, i)),
        }
    }
    Ok(u8::from(!ok))
}

fn cmd_read(a: &Args) -> Result<u8, String> {
    if a.pos.len() != 2 {
        cli::usage_error("read needs FILE");
    }
    for r in rows(&a.pos[1])? {
        out!("{}", r.join("\t"));
    }
    Ok(0)
}

fn run() -> Result<u8, String> {
    let a = parse_args();
    match a.pos.first().map(String::as_str) {
        None => {
            eprintln!("{USAGE}");
            Ok(2)
        }
        Some("panel") => cmd_panel(&a),
        Some("slots") => cmd_slots(&a),
        Some("read") => cmd_read(&a),
        Some(x) => cli::usage_error(format_args!("unknown command '{x}'")),
    }
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    match run() {
        Ok(c) => ExitCode::from(c),
        Err(e) => {
            eprintln!("panelassign: {e}");
            ExitCode::from(2)
        }
    }
}
