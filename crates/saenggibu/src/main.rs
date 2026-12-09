//! `saenggibu`: check 학교생활기록부 sentences for NEIS byte limits and the
//! 기재요령's 기재 금지 사항, one text or a whole class file.
use std::io::{Read, Write};
use std::process::ExitCode;

use saenggibu::json::{self, Json, push_str};
use saenggibu::{frame, run};

const USAGE: &str = "생기부 점검기 (saenggibu)

  saenggibu [FILE] [--area AREA] [--level high|middle|elementary] [--year YEAR] [--newline 1|2] [--school NAMES] [--json]
  saenggibu --batch FILE [-o REPORT.xlsx] [--sheet N] [--header ROW] [--col LETTER=AREA]... [--json]
  saenggibu --areas [--level high|middle|elementary]

Checks one text (FILE, or standard input when absent or `-`) for its NEIS
bytes against the area's limit and for 기재 금지 사항 the 학교생활기록부
기재요령 lists (공인어학시험, 교외상, 논문, 대학명, 부모 직업, …):

  saenggibu --area behavior < 행특.txt

--area      subject_note (세특, default), individual_note, behavior (행특),
            autonomous, club, career, volunteer, reading_common, …: see --areas
--level     high (default), middle or elementary
--school    the school's own names, comma-separated (가람고,가람제): found as
            재학 학교를 알 수 있는 내용 (고등학교)
--year      school year of the rules (default: the newest for the level)
--newline   bytes per line break: 1 (기재요령, default) or 2
--batch     an .xlsx or CSV with one student per row and one area per column
            (columns are recognised by their headers: 세특, 행특, 자율, 진로 …);
            prints a summary and writes the coloured report to -o
--col B=behavior   check column B as 행특 (--col B=none: do not check it)
--json      the JSON the web app gets

Nothing is sent anywhere. Exit codes: 0 no problem, 1 over a limit or a
suspected 기재 금지 사항, 2 usage or I/O error.";

struct Args {
    file: Option<String>,
    out: Option<String>,
    batch: Option<String>,
    areas: bool,
    json: bool,
    opts: Vec<(String, String)>,
    cols: Vec<(usize, Option<String>)>,
}

fn parse() -> Result<Option<Args>, String> {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut a = Args { file: None, out: None, batch: None, areas: false, json: false, opts: Vec::new(), cols: Vec::new() };
    let mut i = 0;
    while i < argv.len() {
        let s = argv[i].as_str();
        let mut val = || {
            i += 1;
            argv.get(i).cloned().ok_or(format!("{s} needs a value"))
        };
        match s {
            "-h" | "--help" => return Ok(None),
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
                let col = ooxml::col_index(&l.to_ascii_uppercase()).ok_or(format!("bad column {l}"))?;
                a.cols.push((col, (area != "none").then(|| area.to_string())));
            }
            "-" => a.file = Some("-".into()),
            f if f.starts_with('-') => return Err(format!("unknown option {f}")),
            f => {
                if a.file.is_some() {
                    return Err("one FILE at a time".into());
                }
                a.file = Some(f.into());
            }
        }
        i += 1;
    }
    Ok(Some(a))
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
        None | Some("-") => {
            let mut b = Vec::new();
            std::io::stdin().read_to_end(&mut b).map_err(|e| e.to_string())?;
            Ok(b)
        }
        Some(p) => std::fs::read(p).map_err(|e| format!("{p}: {e}")),
    }
}

fn s<'a>(j: &'a Json, k: &str) -> &'a str {
    j.get(k).and_then(Json::as_str).unwrap_or("")
}
fn n(j: &Json, k: &str) -> usize {
    j.get(k).and_then(Json::as_usize).unwrap_or(0)
}

fn print_findings(out: &mut String, m: &Json, indent: &str) {
    for f in m.get("findings").and_then(Json::as_arr).unwrap_or(&[]) {
        out.push_str(&format!("{indent}{} '{}' — {} ({})\n", s(f, "category_name"), s(f, "text"), s(f, "message"), s(f, "source")));
    }
}

fn main() -> ExitCode {
    let a = match parse() {
        Ok(Some(a)) => a,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("saenggibu: {e}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let opts = opts_json(&a);
    let (op, input) = if a.areas {
        ("info", Vec::new())
    } else if let Some(b) = &a.batch {
        match read_input(Some(b)) {
            Ok(x) => ("batch", x),
            Err(e) => {
                eprintln!("saenggibu: {e}");
                return ExitCode::from(2);
            }
        }
    } else {
        match read_input(a.file.as_deref()) {
            Ok(x) => ("check", x),
            Err(e) => {
                eprintln!("saenggibu: {e}");
                return ExitCode::from(2);
            }
        }
    };
    let o = run(op, &input, opts.as_bytes());
    let m = match json::parse(&o.meta) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("saenggibu: internal error {e}");
            return ExitCode::from(2);
        }
    };
    if m.get("ok").and_then(Json::as_bool) != Some(true) {
        eprintln!("saenggibu: {}", s(&m, "message"));
        return ExitCode::from(2);
    }
    if let (Some(path), false) = (&a.out, o.data.is_empty()) {
        if let Err(e) = std::fs::write(path, &o.data) {
            eprintln!("saenggibu: {path}: {e}");
            return ExitCode::from(2);
        }
    }
    let mut out = String::new();
    let mut problem = false;
    if a.json {
        out.push_str(&o.meta);
        out.push('\n');
        let _ = frame; // the same bytes the WebAssembly module returns, without the frame
    }
    match op {
        "info" if !a.json => {
            let want_level = a.opts.iter().find(|(k, _)| k == "level").map(|(_, v)| v.trim_matches('"').to_string());
            for rs in m.get("rulesets").and_then(Json::as_arr).unwrap_or(&[]) {
                if want_level.as_deref().is_some_and(|l| l != s(rs, "level")) {
                    continue;
                }
                out.push_str(&format!("{} (--year {} --level {})\n", s(rs, "title"), n(rs, "year"), s(rs, "level")));
                for ar in rs.get("areas").and_then(Json::as_arr).unwrap_or(&[]) {
                    out.push_str(&format!("  {:<16} {:>5}자 {:>5}바이트  {}\n", s(ar, "id"), n(ar, "chars"), n(ar, "bytes"), s(ar, "name")));
                }
            }
            out.push_str(&format!("바이트: {} ({})\n", s(&m, "byte_rule"), s(&m, "byte_source")));
        }
        "check" => {
            problem = m.get("over").and_then(Json::as_bool) == Some(true) || !m.get("findings").and_then(Json::as_arr).unwrap_or(&[]).is_empty();
            if !a.json {
                out.push_str(&format!(
                    "{} ({}): {}바이트 / 한도 {}바이트, {}자, {}줄\n",
                    s(&m, "area_name"),
                    s(&m, "ruleset"),
                    n(&m, "bytes"),
                    n(&m, "limit"),
                    n(&m, "chars"),
                    n(&m, "lines")
                ));
                if m.get("over").and_then(Json::as_bool) == Some(true) {
                    out.push_str(&format!("  한도를 {}바이트 넘었어요.\n", n(&m, "over_by")));
                    if let Some(t) = m.get("trim").filter(|t| !matches!(t, Json::Null)) {
                        let text = String::from_utf8_lossy(&input);
                        let keep: String = char::decode_utf16(text.encode_utf16().take(n(t, "cut"))).map(|c| c.unwrap_or('\u{fffd}')).collect();
                        let tail: String = keep.chars().rev().take(20).collect::<Vec<_>>().into_iter().rev().collect();
                        out.push_str(&format!(
                            "  자를 곳: …{}{}\n",
                            tail,
                            if t.get("sentence").and_then(Json::as_bool) == Some(true) { " (문장 끝)" } else { "" }
                        ));
                    }
                }
                print_findings(&mut out, &m, "  ");
            }
        }
        "batch" => {
            let sm = m.get("summary").cloned().unwrap_or(Json::Null);
            problem = n(&sm, "over") + n(&sm, "flagged") > 0;
            if !a.json {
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
                let cols = m.get("columns").and_then(Json::as_arr).unwrap_or(&[]);
                let name = |c: usize| cols.iter().find(|x| n(x, "col") == c).map_or(String::new(), |x| s(x, "name").to_string());
                for r in m.get("rows").and_then(Json::as_arr).unwrap_or(&[]) {
                    for c in r.get("cells").and_then(Json::as_arr).unwrap_or(&[]) {
                        let over = c.get("over").and_then(Json::as_bool) == Some(true);
                        let fs = c.get("findings").and_then(Json::as_arr).map_or(0, <[Json]>::len);
                        if !over && fs == 0 {
                            continue;
                        }
                        out.push_str(&format!("{} {} {}바이트/{}", s(r, "label"), name(n(c, "col")), n(c, "bytes"), n(c, "limit")));
                        out.push_str(if over { " 초과\n" } else { "\n" });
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
