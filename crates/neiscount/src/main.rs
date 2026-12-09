//! `neiscount`: NEIS byte counts, area limits and the writing guide's forbidden items for
//! Korean school records, from the command line.

use std::io::{Read, Write};
use std::process::ExitCode;

use neiscount::{ByteRules, Level, RuleSet, check_area, count, json, trim_to};

#[path = "cli_std.rs"]
mod cli;

const HELP: &str = "neiscount - 학교생활기록부 글자수(나이스 바이트)와 기재 금지 사항 점검

사용법:
  neiscount count  [--newline 1|2] [--area 영역 | --limit 바이트] [--json] [파일]
  neiscount check  [--area 영역] [--school 이름,별칭,...] [--json] [파일]
  neiscount trim   (--area 영역 | --limit 바이트) [--newline 1|2] [--json] [파일]
  neiscount limits [--json]
  neiscount rules  [--json]

공통 옵션:
  --year 2024|2025|2026   기재요령 학년도 (기본: 가장 최근)
  --level high|middle|elementary   학교급 (기본: high, 고·중·초도 됨)
  --rules 파일.toml       내장 규칙 대신 규칙 파일 사용 (형식은 README)
  -h, --help              이 도움말
  -V, --version           버전

파일을 주지 않거나 '-'이면 표준 입력을 읽습니다. 입력은 UTF-8.

count   바이트(한글 3, 영문·숫자·공백 1, 엔터 1 = 기재요령 기준), 글자, 줄 수.
        --newline 2 는 엔터를 2바이트로 세는 계산기와 맞출 때.
        --area/--limit 을 주면 남은 바이트, 넘으면 종료 코드 1.
check   기재 금지 사항 의심 표현을 찾음. 찾으면 종료 코드 1, 없으면 0.
        --area 는 그 영역에서 허용되는 것(수상경력의 교내대회 등)을 건너뜀.
        --school 은 재학 학교 이름·별칭·축제명(고등학교).
trim    한도에 맞게 자른 글을 출력. 문장 끝 > 단어 끝 > 글자 순으로 자름.
limits  영역별 최대 글자수와 바이트.
rules   범주와 규칙 목록.

영역 이름: subject_note(과목별 세특), individual_note(개인별 세특), behavior(행특),
  autonomous(자율·자치), club(동아리), career(진로), volunteer(봉사 활동내용),
  award_name(수상명), license(자격증) 등. 'neiscount limits'로 전체를 봅니다.
종료 코드: 0 문제 없음, 1 찾음/넘음, 2 사용법·입력 오류.";

struct Opts {
    cmd: String,
    year: Option<u16>,
    level: Level,
    rules: Option<String>,
    area: Option<String>,
    limit: Option<usize>,
    newline: u32,
    school: Vec<String>,
    json: bool,
    file: Option<String>,
}

fn parse_args() -> Result<Opts, String> {
    let mut args = std::env::args().skip(1);
    let cmd = args.next().ok_or_else(|| HELP.to_string())?;
    if cmd == "-h" || cmd == "--help" || cmd == "help" {
        return Err(HELP.to_string());
    }
    if !["count", "check", "trim", "limits", "rules"].contains(&cmd.as_str()) {
        return Err(format!("알 수 없는 명령: {cmd}\n\n{HELP}"));
    }
    let mut o = Opts {
        cmd,
        year: None,
        level: Level::High,
        rules: None,
        area: None,
        limit: None,
        newline: 1,
        school: Vec::new(),
        json: false,
        file: None,
    };
    while let Some(a) = args.next() {
        let mut val = |name: &str| args.next().ok_or_else(|| format!("{name} 다음에 값이 필요합니다"));
        match a.as_str() {
            "--year" => o.year = Some(val("--year")?.parse().map_err(|_| "--year 는 숫자".to_string())?),
            "--level" => {
                let v = val("--level")?;
                o.level = Level::parse(&v).ok_or_else(|| format!("--level 을 알 수 없음: {v}"))?;
            }
            "--rules" => o.rules = Some(val("--rules")?),
            "--area" => o.area = Some(val("--area")?),
            "--limit" => o.limit = Some(val("--limit")?.parse().map_err(|_| "--limit 은 바이트 수".to_string())?),
            "--newline" => {
                o.newline = match val("--newline")?.as_str() {
                    "1" => 1,
                    "2" => 2,
                    v => return Err(format!("--newline 은 1 또는 2: {v}")),
                }
            }
            "--school" => {
                o.school.extend(val("--school")?.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()))
            }
            "--json" => o.json = true,
            "-h" | "--help" => return Err(HELP.to_string()),
            s if s.starts_with("--") => return Err(format!("알 수 없는 옵션: {s}")),
            _ => {
                if o.file.is_some() {
                    return Err("파일은 하나만 줄 수 있습니다".to_string());
                }
                o.file = Some(a);
            }
        }
    }
    Ok(o)
}

/// The input as `--json` names it: the file, or `-` for standard input.
fn input_name(file: &Option<String>) -> &str {
    file.as_deref().unwrap_or("-")
}

fn read_input(file: &Option<String>) -> Result<String, String> {
    let mut buf = Vec::new();
    match file.as_deref() {
        None | Some("-") => {
            cli::stdin_or_usage(HELP);
            std::io::stdin().read_to_end(&mut buf).map_err(|e| format!("표준 입력: {e}"))?;
        }
        Some(path) => {
            buf = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
        }
    }
    let text = String::from_utf8(buf)
        .map_err(|_| "입력이 UTF-8이 아닙니다 (한글 파일이면 UTF-8로 저장해 주세요)".to_string())?;
    Ok(text.strip_prefix('\u{FEFF}').map(str::to_string).unwrap_or(text))
}

fn rule_set(o: &Opts) -> Result<RuleSet, String> {
    let mut set = match &o.rules {
        Some(path) => {
            let src = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
            RuleSet::from_toml(&src, o.level).map_err(|e| format!("{path}: {e}"))?
        }
        None => match o.year {
            Some(y) => RuleSet::builtin(y, o.level).map_err(|e| e.to_string())?,
            None => RuleSet::latest(o.level),
        },
    };
    if !o.school.is_empty() {
        let terms: Vec<&str> = o.school.iter().map(String::as_str).collect();
        set.add_terms("school-own", &terms).map_err(|e| format!("--school: {e}"))?;
    }
    Ok(set)
}

fn limit_bytes(o: &Opts, set: &RuleSet) -> Result<Option<usize>, String> {
    if let Some(l) = o.limit {
        return Ok(Some(l));
    }
    let Some(area) = &o.area else { return Ok(None) };
    let l = set.limit(area).ok_or_else(|| {
        let names: Vec<&str> = set.limits.iter().map(|l| l.area.as_str()).collect();
        format!("{} {}에는 영역 {area}이 없습니다. 영역: {}", set.year, set.level.korean(), names.join(", "))
    })?;
    Ok(l.bytes())
}

/// 1-based line and column (in characters) of a byte offset.
fn line_col(text: &str, at: usize) -> (usize, usize) {
    let before = &text[..at];
    let line = before.matches('\n').count() + 1;
    let col = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
    (line, col)
}

fn run(o: Opts) -> Result<u8, String> {
    let rules = ByteRules { newline: o.newline, ..ByteRules::OFFICIAL };
    let mut out = std::io::stdout().lock();
    let mut w = |s: &str| -> Result<(), String> {
        match writeln!(out, "{s}") {
            // A closed pipe (`| head`) is not an error of ours.
            Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => std::process::exit(0),
            r => r.map_err(|e| e.to_string()),
        }
    };
    match o.cmd.as_str() {
        "count" => {
            let text = read_input(&o.file)?;
            let c = count(&text, &rules);
            let limit = if o.area.is_some() || o.limit.is_some() { limit_bytes(&o, &rule_set(&o)?)? } else { None };
            if o.json {
                let mut s = json::count(&c);
                let mut found = Vec::new();
                if let Some(l) = limit {
                    s.pop();
                    s.push_str(&format!(",\"limit\":{l},\"over\":{}}}", c.bytes.saturating_sub(l)));
                    if c.bytes > l {
                        let msg = format!("한도 {l} 바이트를 {} 바이트 넘습니다", c.bytes - l);
                        found.push(cli::finding_json("neiscount/over-limit", "high", &msg));
                    }
                }
                w(&cli::json_line(input_name(&o.file), found.is_empty(), &found, &s))?;
            } else {
                w(&format!("{} 바이트, {} 글자, {} 줄", c.bytes, c.chars, c.lines))?;
                if c.unspecified > 0 {
                    w(&format!(
                        "기재요령에 바이트 수가 정해지지 않은 문자 {}개(특수문자·이모지 등)는 UTF-8 길이로 셌습니다",
                        c.unspecified
                    ))?;
                }
                if let Some(l) = limit {
                    if c.bytes > l {
                        w(&format!(
                            "한도 {l} 바이트를 {} 바이트 넘습니다 (한글 약 {}자)",
                            c.bytes - l,
                            (c.bytes - l).div_ceil(3)
                        ))?;
                    } else {
                        w(&format!("한도 {l} 바이트까지 {} 바이트 남았습니다", l - c.bytes))?;
                    }
                }
            }
            Ok(u8::from(limit.is_some_and(|l| c.bytes > l)))
        }
        "check" => {
            let text = read_input(&o.file)?;
            let set = rule_set(&o)?;
            if let Some(area) = &o.area {
                let areas = set.areas();
                if !areas.contains(&area.as_str()) {
                    return Err(format!(
                        "{} {}에는 영역 {area}이 없습니다. 영역: {}",
                        set.year,
                        set.level.korean(),
                        areas.join(", ")
                    ));
                }
            }
            let found = check_area(&text, &set, o.area.as_deref());
            if o.json {
                // One line (CLI.md): the shared fields, then the engine's
                // finding objects (with character and UTF-16 offsets) as "details".
                let fs: Vec<String> = found
                    .iter()
                    .map(|f| {
                        let (l, c) = line_col(&text, f.span.start);
                        let base = cli::finding_json(&format!("neiscount/{}", f.rule_id), "high", f.message);
                        format!(
                            "{},\"line\":{l},\"column\":{c},\"text\":{},\"label\":{},\"source\":{}}}",
                            &base[..base.len() - 1],
                            cli::json_str(&text[f.span.clone()]),
                            cli::json_str(f.label),
                            cli::json_str(f.source)
                        )
                    })
                    .collect();
                let details = format!("{{\"details\":{}}}", json::findings(&text, &found));
                w(&cli::json_line(input_name(&o.file), found.is_empty(), &fs, &details))?;
            } else {
                for f in &found {
                    let (l, c) = line_col(&text, f.span.start);
                    w(&format!("{l}:{c}\t{}\t\"{}\"\t{} ({})", f.label, &text[f.span.clone()], f.message, f.source))?;
                }
                if found.is_empty() {
                    w(&format!("{} {} 기재요령 기준으로 찾은 것이 없습니다", set.year, set.level.korean()))?;
                }
            }
            Ok(u8::from(!found.is_empty()))
        }
        "trim" => {
            let text = read_input(&o.file)?;
            let set = rule_set(&o)?;
            let limit =
                limit_bytes(&o, &set)?.ok_or("trim 에는 --area 나 --limit 이 필요합니다 (한도 없는 영역 제외)")?;
            let t = trim_to(&text, limit, &rules);
            if o.json {
                w(&cli::json_line(input_name(&o.file), true, &[], &json::trim(&t)))?;
            } else {
                w(&text[..t.cut])?;
            }
            Ok(0)
        }
        "limits" => {
            let set = rule_set(&o)?;
            if o.json {
                w(&json::rule_set(&set))?;
            } else {
                w(&format!("{} ({}) 영역별 입력 가능 최대 글자수", set.title, set.level.korean()))?;
                for l in &set.limits {
                    let size = match (l.chars, l.bytes()) {
                        (Some(c), Some(b)) => format!("{c}자 = {b} 바이트"),
                        _ => "제한 없음".to_string(),
                    };
                    let extra = [l.per.as_str(), l.note.as_str()]
                        .iter()
                        .filter(|s| !s.is_empty())
                        .copied()
                        .collect::<Vec<_>>()
                        .join(", ");
                    w(&format!(
                        "{}\t{} {}\t{}{}\t{}",
                        l.area,
                        l.group,
                        l.name,
                        size,
                        if extra.is_empty() { String::new() } else { format!(" ({extra})") },
                        l.page
                    ))?;
                }
            }
            Ok(0)
        }
        "rules" => {
            let set = rule_set(&o)?;
            if o.json {
                w(&json::rule_set(&set))?;
            } else {
                for r in &set.rules {
                    let allow = if r.allow_in.is_empty() {
                        String::new()
                    } else {
                        format!(" (허용 영역: {})", r.allow_in.join(", "))
                    };
                    w(&format!("{}\t{}\t{}\t용어 {}개{}", r.id, r.label, r.source, r.terms.len(), allow))?;
                }
            }
            Ok(0)
        }
        _ => Err(HELP.to_string()),
    }
}

fn main() -> ExitCode {
    cli::std_flags(HELP);
    match parse_args().and_then(run) {
        Ok(code) => ExitCode::from(code),
        Err(msg) => {
            let _ = writeln!(std::io::stderr(), "{msg}");
            ExitCode::from(2)
        }
    }
}
