//! `gongmunapp` command line: the 공문서 점검기 for files and scripts.
use std::io::{Read, Write};
use std::process::ExitCode;

use gongmunapp::{diff, json};

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
gongmunapp - 공문서 점검·고치기, 금액·날짜 표기, 두 글 비교 (the gongmun page's engine)

usage:
  gongmunapp check    [--colon-both] [--petition] [--fragment] [FILE...]
  gongmunapp fix      [--rules LIST] [--colon-both] [--petition] [--fragment] [-o OUT] [FILE]
  gongmunapp amount   AMOUNT...
  gongmunapp datetime [--weekday] TEXT...
  gongmunapp diff     BEFORE AFTER
  gongmunapp op       NAME [--opts JSON] [FILE]

check     a report in Korean per file: each problem with its line, the text,
          the fix, the reason and the manual page. Exit 1 when a file has a
          problem of level error, 0 otherwise.
fix       the text with every mechanical fix applied (LIST: comma-separated
          rule ids; default all), to OUT or standard output; what is left
          goes to standard error.
amount    113560, 113,560원, 일십일만삼천오백육십, 1억 2,500만, 21,345천원
          -> 금113,560원(금일십일만삼천오백육십원)
datetime  2026-12-09 오후 3시 -> 2026. 12. 9. 15:00 (--weekday: 2026. 12. 9.(수) 15:00)
diff      the two files compared: [-removed-]{+added+}
op        one operation of the web page's engine: prints the metadata JSON on
          one line, then the bytes
Files are UTF-8 (a byte order mark is kept); - or no FILE reads standard input.
--colon-both   accept `장소 : 본관` (both sides spaced; 경기도교육청 안내 12쪽)
--petition     민원 문서: honorifics allowed
--fragment     part of a document: no missing-`끝.` report
-h, --help     print this help
-V, --version  print the version

exit status: 0 ok, 1 check found a problem of level error, 2 usage or I/O error";

fn read(file: Option<&str>) -> Result<Vec<u8>, String> {
    match file {
        Some(p) if p != "-" => std::fs::read(p).map_err(|e| format!("{p}: {e}")),
        _ => {
            cli::stdin_or_usage(USAGE);
            let mut buf = Vec::new();
            std::io::stdin()
                .read_to_end(&mut buf)
                .map_err(|e| e.to_string())?;
            Ok(buf)
        }
    }
}

struct Args {
    opts: String,
    rules: Vec<String>,
    out: Option<String>,
    weekday: bool,
    raw_opts: Option<String>,
    rest: Vec<String>,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut a = Args {
        opts: String::new(),
        rules: Vec::new(),
        out: None,
        weekday: false,
        raw_opts: None,
        rest: Vec::new(),
    };
    let (mut colon, mut petition, mut fragment) = (false, false, false);
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--colon-both" => colon = true,
            "--petition" => petition = true,
            "--fragment" => fragment = true,
            "--weekday" => a.weekday = true,
            "--rules" | "-o" | "--opts" => {
                let flag = args[i].clone();
                i += 1;
                let v = args.get(i).ok_or(format!("{flag} needs a value"))?.clone();
                match flag.as_str() {
                    "--rules" => {
                        for r in v.split(',').map(str::trim).filter(|r| !r.is_empty()) {
                            if gongmun::rule(r).is_none() {
                                return Err(format!("unknown rule {r} (see: gongmun rules)"));
                            }
                            a.rules.push(r.to_string());
                        }
                    }
                    "-o" => a.out = Some(v),
                    _ => a.raw_opts = Some(v),
                }
            }
            "--" => {
                a.rest.extend(args[i + 1..].iter().cloned());
                break;
            }
            x if x.starts_with("--") => return Err(format!("unknown option {x}\n{USAGE}")),
            x => a.rest.push(x.to_string()),
        }
        i += 1;
    }
    let mut o = format!(
        "{{\"colon_both\":{colon},\"petition\":{petition},\"require_end\":{},\"rules\":[",
        !fragment
    );
    for (k, r) in a.rules.iter().enumerate() {
        if k > 0 {
            o.push(',');
        }
        json::push_str(&mut o, r);
    }
    o.push_str("]}");
    a.opts = o;
    Ok(a)
}

fn meta(o: &gongmunapp::Output) -> Result<json::Json, String> {
    let m = json::parse(&o.meta)?;
    if let Some(e) = m.get("message").and_then(json::Json::as_str) {
        if m.get("error").is_some() {
            return Err(e.to_string());
        }
    }
    Ok(m)
}

fn s<'a>(f: &'a json::Json, k: &str) -> &'a str {
    f.get(k).and_then(json::Json::as_str).unwrap_or("")
}

fn line_of(text: &[u8], at: usize) -> usize {
    text[..at.min(text.len())]
        .iter()
        .filter(|&&b| b == b'\n')
        .count()
        + 1
}

fn check(a: &Args, out: &mut impl Write) -> Result<u8, String> {
    let files: Vec<Option<&str>> = if a.rest.is_empty() {
        vec![None]
    } else {
        a.rest.iter().map(|f| Some(f.as_str())).collect()
    };
    let mut code = 0;
    for file in files {
        let text = read(file)?;
        let m = meta(&gongmunapp::run("check", &text, a.opts.as_bytes()))?;
        let found = m
            .get("findings")
            .and_then(json::Json::as_arr)
            .unwrap_or(&[]);
        let name = file.unwrap_or("-");
        let fixable = m.get("fixable").and_then(json::Json::as_usize).unwrap_or(0);
        let w = |e: std::io::Error| e.to_string();
        if found.is_empty() {
            writeln!(out, "{name}: 고칠 곳이 없어요.").map_err(w)?;
            continue;
        }
        writeln!(
            out,
            "{name}: {}건 (바로 고칠 수 있는 것 {fixable}건)",
            found.len()
        )
        .map_err(w)?;
        for f in found {
            let at = f.get("start").and_then(json::Json::as_usize).unwrap_or(0);
            let fix = match f.get("fix").and_then(json::Json::as_str) {
                Some(x) => format!("‘{}’ → ‘{}’", s(f, "text"), x),
                None => format!("‘{}’ (직접 판단)", s(f, "text")),
            };
            writeln!(
                out,
                "  {}번째 줄 · {} · {fix}\n      {} [{}]",
                line_of(&text, at),
                s(f, "title"),
                s(f, "message"),
                s(f, "source")
            )
            .map_err(w)?;
            if s(f, "level") == "error" {
                code = 1;
            }
        }
    }
    Ok(code)
}

fn run() -> Result<u8, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().ok_or(USAGE)?.as_str();
    if cmd == "-h" || cmd == "--help" {
        println!("{USAGE}");
        return Ok(0);
    }
    let a = parse(&args[1..])?;
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let w = |e: std::io::Error| e.to_string();
    match cmd {
        "check" => check(&a, &mut out),
        "fix" => {
            if a.rest.len() > 1 {
                return Err(String::from("fix takes one FILE"));
            }
            let text = read(a.rest.first().map(String::as_str))?;
            let r = gongmunapp::run("fix", &text, a.opts.as_bytes());
            let m = meta(&r)?;
            match &a.out {
                Some(p) => std::fs::write(p, &r.data).map_err(|e| format!("{p}: {e}"))?,
                None => out.write_all(&r.data).map_err(w)?,
            }
            let left = m.get("left").and_then(json::Json::as_usize).unwrap_or(0);
            if left > 0 {
                eprintln!(
                    "gongmunapp: 직접 판단할 것 {left}건이 남았어요 (gongmunapp check로 보기)."
                );
            }
            Ok(0)
        }
        "amount" => {
            if a.rest.is_empty() {
                return Err(String::from("amount needs a value"));
            }
            for v in &a.rest {
                let m = meta(&gongmunapp::run("amount", v.as_bytes(), b"{}"))
                    .map_err(|e| format!("{v}: {e}"))?;
                writeln!(out, "{}", s(&m, "text")).map_err(w)?;
            }
            Ok(0)
        }
        "datetime" => {
            let text = a.rest.join(" ");
            let o = format!("{{\"weekday\":{}}}", a.weekday);
            let r = gongmunapp::run("datetime", text.as_bytes(), o.as_bytes());
            let m = meta(&r)?;
            out.write_all(&r.data).map_err(w)?;
            writeln!(out).map_err(w)?;
            for f in m
                .get("findings")
                .and_then(json::Json::as_arr)
                .unwrap_or(&[])
            {
                if f.get("fix").and_then(json::Json::as_str).is_none() {
                    eprintln!("‘{}’: {}", s(f, "text"), s(f, "message"));
                }
            }
            Ok(0)
        }
        "diff" => {
            let [x, y] = a.rest.as_slice() else {
                return Err(String::from("diff takes BEFORE and AFTER"));
            };
            let (before, _) = gongmunapp::decode(&read(Some(x))?);
            let (after, _) = gongmunapp::decode(&read(Some(y))?);
            for seg in diff::diff(&before, &after) {
                match seg.kind {
                    diff::Kind::Same => write!(out, "{}", seg.text),
                    diff::Kind::Del => write!(out, "[-{}-]", seg.text),
                    diff::Kind::Ins => write!(out, "{{+{}+}}", seg.text),
                }
                .map_err(w)?;
            }
            Ok(0)
        }
        "op" => {
            let name = a.rest.first().ok_or("op needs a NAME")?;
            let input = if name == "rules" {
                Vec::new()
            } else {
                read(a.rest.get(1).map(String::as_str))?
            };
            let opts = a.raw_opts.as_deref().unwrap_or("{}");
            let r = gongmunapp::run(name, &input, opts.as_bytes());
            writeln!(out, "{}", r.meta).map_err(w)?;
            out.write_all(&r.data).map_err(w)?;
            Ok(u8::from(r.meta.starts_with("{\"error\"")))
        }
        _ => Err(format!("unknown command {cmd}\n{USAGE}")),
    }
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("gongmunapp: {e}");
            ExitCode::from(2)
        }
    }
}
