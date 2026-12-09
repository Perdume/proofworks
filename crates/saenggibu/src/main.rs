//! `saenggibu`: check 학교생활기록부 sentences for NEIS byte limits and the
//! 기재요령's 기재 금지 사항, one text or a whole class file.
use std::io::Write;
use std::process::ExitCode;

use saenggibu::json::{self, Json, push_str};
use saenggibu::run;

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "saenggibu - 생기부 점검기: 나이스 바이트 한도와 기재 금지 사항 (한 학생 글, 반 전체 파일)

사용법:
  saenggibu [--area 영역] [--level high|middle|elementary] [--year 학년도] [--newline 1|2]
            [--school 이름,...] [--json] [파일]
  saenggibu --batch 파일 [-o 결과.xlsx] [--sheet N] [--header 행] [--col 열=영역]... [--json]
  saenggibu --areas [--level high|middle|elementary] [--json]

한 학생 글: 파일을 주지 않거나 '-'이면 표준 입력을 읽습니다(UTF-8). 나이스 바이트
(한글 3, 영문·숫자·공백 1, 엔터 1)를 영역 한도와 비교하고, 학교생활기록부 기재요령이
적지 말라는 것(공인어학시험, 교외상, 논문, 대학명, 부모 직업 등)으로 보이는 표현을 찾습니다.

  saenggibu --area behavior < 행특.txt

--area      subject_note(과목별 세특, 기본), individual_note(개인별 세특), behavior(행특),
            autonomous(자율·자치), club(동아리), career(진로), volunteer(봉사) 등: --areas로 전체
--level     high(고, 기본), middle(중), elementary(초)
--year      기재요령 학년도 (기본: 그 학교급의 가장 최근). 규칙은 학년도마다 바뀝니다
--newline   엔터 1바이트(기재요령, 기본) 또는 2바이트
--school    재학 학교 이름·별칭·축제명, 쉼표로 구분(가람고,가람제): 고등학교에서 찾음
--batch     학생 한 명이 한 줄, 영역 하나가 한 열인 엑셀(.xlsx)이나 CSV. 머리글(세특, 행특,
            자율, 진로 …)로 열을 알아보고, 요약을 쓰고, 문제 칸을 칠하고 메모를 단 결과를 -o에 저장
--sheet     시트 번호(1부터), --header 머리글 행(1부터)
--col B=behavior   B열을 행특으로 점검 (--col B=none: 점검하지 않음)
--json      한 줄 JSON: input, ok, findings(규칙 saenggibu/over-limit 또는 saenggibu/<규칙>),
            그 뒤에 웹 화면이 받는 결과(한 학생 글의 찾은 목록은 details)
-h, --help  이 도움말    -V, --version  버전

어디로도 보내지 않습니다(인터넷 없이 동작).
종료 코드: 0 문제 없음, 1 한도 초과나 기재 금지 사항 의심, 2 사용법·입력 오류.
";

struct Args {
    file: Option<String>,
    out: Option<String>,
    batch: Option<String>,
    areas: bool,
    json: bool,
    opts: Vec<(String, String)>,
    cols: Vec<(usize, Option<String>)>,
}

fn parse() -> Result<Args, String> {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut a = Args { file: None, out: None, batch: None, areas: false, json: false, opts: Vec::new(), cols: Vec::new() };
    let mut i = 0;
    let mut operands = Vec::new();
    while i < argv.len() {
        let s = argv[i].as_str();
        let mut val = || {
            i += 1;
            argv.get(i).cloned().ok_or(format!("{s} needs a value"))
        };
        match s {
            "--" => {
                operands.extend(argv[i + 1..].iter().cloned());
                break;
            }
            "-o" | "--out" => a.out = Some(val()?),
            "--batch" => a.batch = Some(val()?),
            "--areas" => a.areas = true,
            "--json" => a.json = true,
            "--area" | "--level" | "--school" => {
                let v = val()?;
                let mut q = String::new();
                push_str(&mut q, &v);
                a.opts.push((s[2..].to_string(), q));
            }
            "--year" | "--newline" | "--sheet" | "--header" => {
                let v = val()?;
                let n: usize = v.parse().map_err(|_| format!("{s} needs a number"))?;
                // --sheet is 1-based on the command line
                let n = if s == "--sheet" { n.checked_sub(1).ok_or("--sheet counts from 1")? } else { n };
                a.opts.push((s[2..].to_string(), n.to_string()));
            }
            "--col" => {
                let v = val()?;
                let (l, area) = v.split_once('=').ok_or("--col needs LETTER=AREA")?;
                let col = ooxml::col_index(&l.to_ascii_uppercase()).ok_or(format!("bad column '{l}'"))?;
                a.cols.push((col, (area != "none").then(|| area.to_string())));
            }
            "-" => operands.push("-".into()),
            f if f.starts_with('-') => return Err(format!("unknown option '{f}'")),
            f => operands.push(f.into()),
        }
        i += 1;
    }
    match operands.len() {
        0 => {}
        1 if a.batch.is_none() && !a.areas => a.file = operands.pop(),
        _ => return Err(format!("unexpected argument '{}'", operands[usize::from(a.batch.is_none() && !a.areas)])),
    }
    Ok(a)
}

fn opts_json(a: &Args) -> String {
    let mut o = String::from("{");
    for (i, (k, v)) in a.opts.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = std::fmt::Write::write_fmt(&mut o, format_args!("\"{k}\":{v}"));
    }
    if !a.cols.is_empty() {
        if !a.opts.is_empty() {
            o.push(',');
        }
        o.push_str("\"columns\":[");
        for (i, (c, area)) in a.cols.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            let _ = std::fmt::Write::write_fmt(&mut o, format_args!("{{\"col\":{c},\"area\":"));
            match area {
                Some(x) => push_str(&mut o, x),
                None => o.push_str("null"),
            }
            o.push('}');
        }
        o.push(']');
    }
    o.push('}');
    o
}

fn read_input(f: Option<&str>) -> Result<Vec<u8>, String> {
    match f {
        None | Some("-") => Ok(cli::read_stdin(USAGE)),
        Some(p) => std::fs::read(p).map_err(|e| format!("{p}: {e}")),
    }
}

fn s<'a>(j: &'a Json, k: &str) -> &'a str {
    j.get(k).and_then(Json::as_str).unwrap_or("")
}
fn n(j: &Json, k: &str) -> usize {
    j.get(k).and_then(Json::as_usize).unwrap_or(0)
}
fn over(j: &Json) -> bool {
    j.get("over").and_then(Json::as_bool) == Some(true)
}
fn list<'a>(j: &'a Json, k: &str) -> &'a [Json] {
    j.get(k).and_then(Json::as_arr).unwrap_or(&[])
}

/// `j` as JSON text (strings escaped the way CLI.md asks: one object per line).
fn write_json(j: &Json, o: &mut String) {
    match j {
        Json::Null => o.push_str("null"),
        Json::Bool(b) => o.push_str(if *b { "true" } else { "false" }),
        Json::Num(x) if x.fract() == 0.0 && x.abs() < 9e15 => o.push_str(&(*x as i64).to_string()),
        Json::Num(x) => o.push_str(&x.to_string()),
        Json::Str(t) => o.push_str(&cli::json_str(t)),
        Json::Arr(v) => {
            o.push('[');
            for (i, x) in v.iter().enumerate() {
                if i > 0 {
                    o.push(',');
                }
                write_json(x, o);
            }
            o.push(']');
        }
        Json::Obj(v) => {
            o.push('{');
            for (i, (k, x)) in v.iter().enumerate() {
                if i > 0 {
                    o.push(',');
                }
                o.push_str(&cli::json_str(k));
                o.push(':');
                write_json(x, o);
            }
            o.push('}');
        }
    }
}

/// The page's result as a report for [`cli::json_line`]: without `ok`, and
/// with a top-level `findings` list renamed `details` (CLI.md).
fn report(m: &Json) -> String {
    let Json::Obj(v) = m else { return "{}".into() };
    let kept: Vec<(String, Json)> = v
        .iter()
        .filter(|(k, _)| k != "ok")
        .map(|(k, x)| (if k == "findings" { "details".to_string() } else { k.clone() }, x.clone()))
        .collect();
    let mut o = String::new();
    write_json(&Json::Obj(kept), &mut o);
    o
}

/// The CLI.md finding objects of one checked text (a whole text, or one cell
/// of a class file when `at` holds its place).
fn cli_findings(c: &Json, at: &str) -> Vec<String> {
    let mut out = Vec::new();
    if over(c) {
        let msg = format!("한도 {}바이트를 {}바이트 넘었어요 (지금 {}바이트)", n(c, "limit"), n(c, "over_by"), n(c, "bytes"));
        out.push(cli::finding_with(
            "saenggibu/over-limit",
            "high",
            &msg,
            format!("{at}\"bytes\":{},\"limit\":{}", n(c, "bytes"), n(c, "limit")).trim_end_matches(','),
        ));
    }
    for f in list(c, "findings") {
        let extra = format!(
            "{at}\"text\":{},\"category\":{},\"source\":{}",
            cli::json_str(s(f, "text")),
            cli::json_str(s(f, "category_name")),
            cli::json_str(s(f, "source"))
        );
        out.push(cli::finding_with(&format!("saenggibu/{}", s(f, "rule_id")), "high", s(f, "message"), &extra));
    }
    out
}

fn print_findings(out: &mut String, m: &Json, indent: &str) {
    for f in list(m, "findings") {
        out.push_str(&format!("{indent}{} '{}' — {} ({})\n", s(f, "category_name"), s(f, "text"), s(f, "message"), s(f, "source")));
    }
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let a = match parse() {
        Ok(a) => a,
        Err(e) => cli::usage_error(e),
    };
    let opts = opts_json(&a);
    let (op, input, name) = if a.areas {
        ("info", Vec::new(), String::new())
    } else if let Some(b) = &a.batch {
        match read_input(Some(b)) {
            Ok(x) => ("batch", x, b.clone()),
            Err(e) => cli::fatal(e),
        }
    } else {
        match read_input(a.file.as_deref()) {
            Ok(x) => ("check", x, a.file.clone().unwrap_or_else(|| "-".into())),
            Err(e) => cli::fatal(e),
        }
    };
    let o = run(op, &input, opts.as_bytes());
    let m = match json::parse(&o.meta) {
        Ok(m) => m,
        Err(e) => cli::fatal(format_args!("internal error {e}")),
    };
    if m.get("ok").and_then(Json::as_bool) != Some(true) {
        let msg = s(&m, "message").to_string();
        if a.json && op != "info" {
            // an unreadable file is still one line (CLI.md), with exit 2
            let line = format!("{{\"input\":{},\"ok\":false,\"error\":{},\"findings\":[]}}\n", cli::json_str(&name), cli::json_str(&msg));
            let _ = std::io::stdout().write_all(line.as_bytes());
        }
        cli::fatal(msg);
    }
    if let (Some(path), false) = (&a.out, o.data.is_empty()) {
        if let Err(e) = std::fs::write(path, &o.data) {
            cli::fatal(format_args!("{path}: {e}"));
        }
    }
    let mut out = String::new();
    let mut problem = false;
    match op {
        "info" if a.json => {
            out.push_str(&o.meta);
            out.push('\n');
        }
        "info" => {
            let want_level = a.opts.iter().find(|(k, _)| k == "level").map(|(_, v)| v.trim_matches('"').to_string());
            for rs in list(&m, "rulesets") {
                if want_level.as_deref().is_some_and(|l| l != s(rs, "level")) {
                    continue;
                }
                out.push_str(&format!("{} (--year {} --level {})\n", s(rs, "title"), n(rs, "year"), s(rs, "level")));
                for ar in list(rs, "areas") {
                    out.push_str(&format!(
                        "  {:<16} {:>5}자 {:>5}바이트  {}\n",
                        s(ar, "id"),
                        n(ar, "chars"),
                        n(ar, "bytes"),
                        s(ar, "name")
                    ));
                }
            }
            out.push_str(&format!("바이트: {} ({})\n", s(&m, "byte_rule"), s(&m, "byte_source")));
        }
        "check" => {
            let fs = cli_findings(&m, "");
            problem = !fs.is_empty();
            if a.json {
                out.push_str(&cli::json_line(&name, !problem, &fs, &report(&m)));
                out.push('\n');
            } else {
                out.push_str(&format!(
                    "{} ({}): {}바이트 / 한도 {}바이트, {}자, {}줄\n",
                    s(&m, "area_name"),
                    s(&m, "ruleset"),
                    n(&m, "bytes"),
                    n(&m, "limit"),
                    n(&m, "chars"),
                    n(&m, "lines")
                ));
                if over(&m) {
                    out.push_str(&format!("  한도를 {}바이트 넘었어요.\n", n(&m, "over_by")));
                    if let Some(t) = m.get("trim").filter(|t| !matches!(t, Json::Null)) {
                        let text = String::from_utf8_lossy(&input);
                        let keep: String =
                            char::decode_utf16(text.encode_utf16().take(n(t, "cut"))).map(|c| c.unwrap_or('\u{fffd}')).collect();
                        let tail: String = keep.chars().rev().take(20).collect::<Vec<_>>().into_iter().rev().collect();
                        out.push_str(&format!(
                            "  자를 곳: …{}{}\n",
                            tail,
                            match s(t, "boundary") {
                                "sentence" => " (문장 끝)",
                                "word" => " (낱말 끝)",
                                _ => "",
                            }
                        ));
                    }
                }
                print_findings(&mut out, &m, "  ");
            }
        }
        "batch" => {
            let sm = m.get("summary").cloned().unwrap_or(Json::Null);
            problem = n(&sm, "over") + n(&sm, "flagged") > 0;
            let cols = list(&m, "columns");
            let name_of = |c: usize| cols.iter().find(|x| n(x, "col") == c).map_or(String::new(), |x| s(x, "name").to_string());
            let letter_of = |c: usize| cols.iter().find(|x| n(x, "col") == c).map_or(String::new(), |x| s(x, "letter").to_string());
            if a.json {
                let mut fs = Vec::new();
                for r in list(&m, "rows") {
                    for c in list(r, "cells") {
                        let at = format!(
                            "\"cell\":{},\"row\":{},\"student\":{},\"column\":{},",
                            cli::json_str(&format!("{}{}", letter_of(n(c, "col")), n(r, "row"))),
                            n(r, "row"),
                            cli::json_str(s(r, "label")),
                            cli::json_str(&name_of(n(c, "col")))
                        );
                        fs.extend(cli_findings(c, &at));
                    }
                }
                out.push_str(&cli::json_line(&name, !problem, &fs, &report(&m)));
                out.push('\n');
            } else {
                out.push_str(&format!(
                    "{}: 학생 {}명, 칸 {}개 — 한도 초과 {}칸, 금지 의심 {}칸({}건), 문제 없음 {}칸\n",
                    s(&m, "ruleset"),
                    n(&sm, "students"),
                    n(&sm, "cells"),
                    n(&sm, "over"),
                    n(&sm, "flagged"),
                    n(&sm, "findings"),
                    n(&sm, "clean")
                ));
                for r in list(&m, "rows") {
                    for c in list(r, "cells") {
                        if !over(c) && list(c, "findings").is_empty() {
                            continue;
                        }
                        out.push_str(&format!("{} {} {}바이트/{}", s(r, "label"), name_of(n(c, "col")), n(c, "bytes"), n(c, "limit")));
                        out.push_str(if over(c) { " 초과\n" } else { "\n" });
                        print_findings(&mut out, c, "  ");
                    }
                }
                if let Some(p) = &a.out {
                    out.push_str(&format!("결과 엑셀: {p}\n"));
                }
            }
        }
        _ => {}
    }
    let _ = std::io::stdout().write_all(out.as_bytes());
    if problem { ExitCode::from(1) } else { ExitCode::SUCCESS }
}
