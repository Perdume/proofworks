//! `clubassign`: club, after-school class and elective assignment from the command line (the
//! same engine as the offline web page).
use std::process::ExitCode;

use clubassign::json::{self, Json};
use clubassign::{assign, export, survey, table, verify};

#[path = "cli_std.rs"]
mod cli;

/// `println!` that stops quietly when the reader goes away (`| head`).
macro_rules! out {
    () => {{ use std::io::Write; let _ = writeln!(std::io::stdout()); }};
    ($($a:tt)*) => {{ use std::io::Write; let _ = writeln!(std::io::stdout(), $($a)*); }};
}

const USAGE: &str = "clubassign - 동아리·방과후·선택과목 희망 배정

usage:
  clubassign solve SURVEY --cap CAPS [--fixed FILE] [--forbid FILE] [--priority 3,2,1]
                   [--policy min-unassigned|rank-maximal] [--seed TEXT] [--title T]
                   [--keep-spellings] [--xlsx OUT.xlsx] [--hwpx OUT.hwpx] [--csv OUT.csv]
                   [--json]
  clubassign inspect SURVEY [--json]
  clubassign verify RESULT.xlsx [--json]
  clubassign read FILE

Tables are .xlsx, CSV/TSV (UTF-8 or CP949) or text, '-' for standard input.
SURVEY has 학번 (or 학년, 반, 번호), 이름, 학년 and 1지망, 2지망, ... columns; a Google
  Forms grid question (희망 [1지망], 희망 [2지망], or 순위 [코딩반] holding 1지망) works too.
  Spellings that differ only in spaces, case or width (코딩반 / 코딩 반) are one club
  unless --keep-spellings. A student who answered twice keeps the later answer.
CAPS has 동아리, 정원. --fixed lists 학번 or 이름 and 동아리 (placed first); --forbid
  lists last year's clubs the same way (not given again). --priority serves those grades
  first, in that order.
Policies: min-unassigned (default): fewest students without a club, then most 1st choices,
  then most 1st-or-2nd; rank-maximal: most 1st choices, then most 1st-or-2nd, ..., then most
  placed. Ties go by a draw anyone can repeat: SHA-256 of 'clubassign/1' + newline + --seed,
  then drawproof's Fisher-Yates over the students in student-number order.
solve prints the four methods side by side (the two policies, 1st-choice lottery then the
  seats left, everyone picks in draw order) and the students left without a club; the
  answer is checked against its own certificate before it is printed. The .xlsx has a
  certificate sheet: verify checks a result workbook against it (sorting rows is fine,
  moving a student is not) and lists who differs from the best assignment.
inspect shows the columns found, the clubs and the spelling groups.
read prints the rows a table file holds (tab-separated).

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: solve 0 every student placed, 1 some without a club; verify 0 the best
assignment, 1 not the best or changed; 2 usage or input error";

/// Options that take a value.
const VALUED: &[&str] = &["--cap", "--fixed", "--forbid", "--priority", "--policy", "--seed", "--title", "--xlsx", "--hwpx", "--csv"];
/// Options without a value.
const SWITCHES: &[&str] = &["--keep-spellings", "--json"];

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
                Some(v) => a.opts.push((x, v)),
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
        eprintln!("clubassign: {path}: {w}");
    }
    Ok(t.rows)
}

fn write_out(path: &str, data: &[u8]) -> Result<(), String> {
    std::fs::write(path, data).map_err(|e| format!("{path}: {e}"))
}

/// A report object without its `ok` (the JSON line has its own).
fn without_ok(meta: &str) -> String {
    let mut j = json::parse(meta).unwrap_or(Json::Obj(Vec::new()));
    if let Json::Obj(o) = &mut j {
        o.retain(|(k, _)| k != "ok");
    }
    let mut s = String::new();
    json::write(&mut s, &j);
    s
}

fn input(a: &Args) -> Result<survey::Input, String> {
    let policy = match a.get("--policy").unwrap_or("min-unassigned") {
        p => choicealloc::prefs::Policy::parse(p).unwrap_or_else(|| cli::usage_error(format_args!("unknown policy '{p}' (min-unassigned, rank-maximal)"))),
    };
    let priority = match a.get("--priority") {
        Some(s) => survey::parse_priority(s).unwrap_or_else(|e| cli::usage_error(e)),
        None => Vec::new(),
    };
    let mut inp = survey::Input {
        survey: rows(&a.pos[1])?,
        caps: a.get("--cap").map(rows).transpose()?.unwrap_or_default(),
        fixed: a.get("--fixed").map(rows).transpose()?.unwrap_or_default(),
        forbid: a.get("--forbid").map(rows).transpose()?.unwrap_or_default(),
        priority,
        policy,
        seed: a.get("--seed").unwrap_or("").to_string(),
        title: a.get("--title").unwrap_or("").to_string(),
        ..survey::Input::default()
    };
    if a.has("--keep-spellings") {
        inp.separate = survey::survey(&inp)?.groups.iter().map(|g| g.name.clone()).collect();
    }
    Ok(inp)
}

fn cmd_solve(a: &Args) -> Result<u8, String> {
    if a.pos.len() != 2 {
        cli::usage_error("solve needs SURVEY");
    }
    if a.get("--cap").is_none() {
        cli::usage_error("solve needs --cap CAPS (동아리, 정원)");
    }
    let p = survey::problem(&input(a)?)?;
    let ans = assign::solve(&p)?;
    if let Some(out) = a.get("--xlsx") {
        write_out(out, &export::xlsx(&p, &ans))?;
    }
    if let Some(out) = a.get("--hwpx") {
        write_out(out, &export::hwpx(&p, &ans))?;
    }
    if let Some(out) = a.get("--csv") {
        write_out(out, &export::csv(&p, &ans))?;
    }
    let none: Vec<usize> = (0..p.survey.students.len()).filter(|&i| ans.out.assign[i].is_empty()).collect();
    let ok = none.is_empty();
    if a.has("--json") {
        let mut findings: Vec<String> = none
            .iter()
            .map(|&i| {
                let s = &p.survey.students[i];
                cli::finding_with(
                    "clubassign/unassigned",
                    "high",
                    &format!("{}: 배정되지 않았어요 ({})", s.label(), assign::why_unassigned(&p, i)),
                    &format!("\"student\":{},\"row\":{}", cli::json_str(&s.label()), s.row),
                )
            })
            .collect();
        findings.extend(p.notes.iter().map(|n| cli::finding_json("clubassign/note", "low", n)));
        let mut inputs = vec![a.pos[1].clone()];
        inputs.extend(["--cap", "--fixed", "--forbid"].iter().filter_map(|k| a.get(k).map(str::to_string)));
        out!("{}", cli::json_line_all(&inputs, ok, &findings, &without_ok(&assign::answer_json(&p, &ans))));
        return Ok(u8::from(!ok));
    }
    let k = p.survey.k.max(1);
    let (pname, pwords) = assign::policy_words(p.inst.policy);
    out!(
        "동아리 배정: 학생 {}명, 동아리 {}곳, 정원 합 {}",
        p.survey.students.len(),
        p.places.len(),
        p.places.iter().map(|x| u64::from(x.cap)).sum::<u64>()
    );
    out!("정책: {pname} ({pwords})");
    out!("공개 시드: '{}' (SHA-256 {})", p.seed, assign::hex(&p.seed_sha256));
    let mut h = String::from("방식");
    for r in 1..=k {
        h.push_str(&format!("\t{r}지망"));
    }
    h.push_str("\t고정\t미배정");
    out!("{h}");
    for m in &ans.methods {
        let mut line = String::from(m.label);
        if m.id == p.inst.policy.name() {
            line.push_str(" *");
        }
        for x in 0..k {
            line.push_str(&format!("\t{}", m.summary.by_rank.get(x).copied().unwrap_or(0)));
        }
        line.push_str(&format!("\t{}\t{}", m.summary.fixed, m.summary.unassigned));
        out!("{line}");
    }
    out!("(* 이 결과. 증명서 확인: 같은 조건에서 가장 좋은 배정)");
    let load = assign::loads(&p, &ans.out.assign);
    for &i in &none {
        let s = &p.survey.students[i];
        let open: Vec<String> = assign::open_for(&p, i, &load).iter().map(|(j, l)| format!("{} {l}자리", p.places[*j].name)).collect();
        out!(
            "  ! {} ({}번째 줄): 배정되지 않음 - {}; 남은 자리: {}",
            s.label(),
            s.row,
            assign::why_unassigned(&p, i),
            if open.is_empty() { "없음".into() } else { open.join(", ") }
        );
    }
    for n in &p.notes {
        out!("  · {n}");
    }
    Ok(u8::from(!ok))
}

fn cmd_inspect(a: &Args) -> Result<u8, String> {
    if a.pos.len() != 2 {
        cli::usage_error("inspect needs SURVEY");
    }
    let s = survey::survey(&survey::Input { survey: rows(&a.pos[1])?, ..survey::Input::default() })?;
    if a.has("--json") {
        let findings: Vec<String> = s.notes.iter().map(|n| cli::finding_json("clubassign/note", "low", n)).collect();
        out!("{}", cli::json_line(&a.pos[1], true, &findings, &survey::inspect_json(&s)));
        return Ok(0);
    }
    let colname = |c: Option<usize>| c.map_or("-".to_string(), |k| s.header.get(k).cloned().unwrap_or_else(|| table::col_letter(k)));
    out!("학생 {}명, 지망 최대 {}개, 동아리 {}곳", s.students.len(), s.k, s.clubs.len());
    out!("  학번: {} {}", colname(s.columns.id), if s.id_from == "학년·반·번호" { "(학년·반·번호로 만듦)" } else { "" });
    out!("  이름: {}", colname(s.columns.name));
    out!("  학년: {} {}", colname(s.columns.grade), s.grade_from);
    let layout = if s.columns.layout == survey::Layout::ByClub { "동아리별 순위 문항" } else { "지망 열" };
    out!("  {layout}: {}", s.columns.choices.iter().map(|&k| colname(Some(k))).collect::<Vec<_>>().join(", "));
    for c in &s.clubs {
        let sp = if c.spellings.len() > 1 {
            format!(" (합친 철자: {})", c.spellings.iter().skip(1).map(|(w, n)| format!("'{w}' {n}")).collect::<Vec<_>>().join(", "))
        } else {
            String::new()
        };
        out!("{}\t1지망 {}\t전체 {}{sp}", c.name, c.first, c.total);
    }
    for n in &s.near {
        out!("  ? '{}'({}명), '{}'({}명): 이름이 한 글자 달라요. 같은 동아리면 합쳐 주세요", n.from, n.counts.0, n.to, n.counts.1);
    }
    for n in &s.notes {
        out!("  · {n}");
    }
    Ok(0)
}

fn cmd_verify(a: &Args) -> Result<u8, String> {
    if a.pos.len() != 2 {
        cli::usage_error("verify needs RESULT.xlsx");
    }
    let v = verify::verify_xlsx(&read_file(&a.pos[1])?).map_err(|e| format!("{}: {e}", a.pos[1]))?;
    if a.has("--json") {
        let findings: Vec<String> = if v.best { Vec::new() } else { vec![cli::finding_json("clubassign/changed", "high", &v.message)] };
        out!("{}", cli::json_line(&a.pos[1], v.best, &findings, &without_ok(&verify::verdict_json(&v))));
        return Ok(u8::from(!v.best));
    }
    out!("{}", v.message);
    for c in v.changed.iter().take(50) {
        let w = |s: &str| if s.is_empty() { "미배정".to_string() } else { s.to_string() };
        out!("  {} (순번 {}): 파일 {} / 최선 {}", c.label, c.seq, w(&c.now), w(&c.best));
    }
    if !v.detail.is_empty() {
        out!("  (검사기: {})", v.detail);
    }
    Ok(u8::from(!v.best))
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
        Some("solve") => cmd_solve(&a),
        Some("inspect") => cmd_inspect(&a),
        Some("verify") => cmd_verify(&a),
        Some("read") => cmd_read(&a),
        Some(x) => cli::usage_error(format_args!("unknown command '{x}'")),
    }
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    match run() {
        Ok(c) => ExitCode::from(c),
        Err(e) => {
            eprintln!("clubassign: {e}");
            ExitCode::from(2)
        }
    }
}
