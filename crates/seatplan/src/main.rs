//! `seatplan`: seat a class or form groups from the command line (the same engine as the
//! offline web page).
use std::process::ExitCode;

use seatplan::json::{self, Json};

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "seatplan - 자리 배치·모둠 편성: seating charts and groups that keep every rule

usage:
  seatplan solve PROBLEM.json [--seed N] [--effort N] [--json] [--xlsx OUT.xlsx]
                              [--record OUT.json] [--desk top|bottom] [--title T] [--saved DATE]
  seatplan check PROBLEM.json RESULT.json
  seatplan roster FILE
  seatplan load RECORD.json

PROBLEM.json describes the class and the rules (crates/seatplan/README.md):
  {\"mode\": \"seats\", \"students\": [{\"name\": \"김민준\", \"gender\": \"남\"}, ...],
   \"layout\": {\"rows\": 5, \"cols\": 6, \"pair\": 2},
   \"rules\": [{\"type\": \"apart\", \"a\": 0, \"b\": 3}, {\"type\": \"front\", \"student\": 2, \"rows\": 2}]}
solve prints the chart and every rule checked, or the rules that cannot hold together
(exit 0 placed, 1 clash, 3 out of time). RESULT.json is solve --json output
(or any {\"seats\": [[row, col], ...]} / {\"groups\": [...]}); check exits 0 when every rule holds.
roster reads a class list (.xlsx, CSV/TSV in UTF-8 or CP949, one name per line).

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: solve 0 placed, 1 the rules clash, 3 out of time; check 0 every rule
holds, 1 not; 2 usage or input error";

/// Long options any command accepts; anything else starting with `--` is a usage error.
const KNOWN: &[&str] = &["--seed", "--effort", "--json", "--xlsx", "--record", "--desk", "--title", "--saved"];

fn read(path: &str) -> Result<Vec<u8>, String> {
    if path == "-" {
        use std::io::Read;
        let mut v = Vec::new();
        std::io::stdin().read_to_end(&mut v).map_err(|e| e.to_string())?;
        return Ok(v);
    }
    std::fs::read(path).map_err(|e| format!("{path}: {e}"))
}

fn meta(o: &seatplan::Output) -> Result<Json, String> {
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

fn chart(problem: &Json, res: &Json) -> String {
    let names: Vec<String> = problem
        .get("students")
        .and_then(Json::as_arr)
        .unwrap_or(&[])
        .iter()
        .map(|s| match s {
            Json::Str(n) => n.clone(),
            _ => s.get("name").and_then(Json::as_str).unwrap_or("?").to_string(),
        })
        .collect();
    let mut out = String::new();
    if let Some(seats) = res.get("seats").and_then(Json::as_arr) {
        let l = problem.get("layout");
        let num = |k: &str| l.and_then(|l| l.get(k)).and_then(Json::as_usize).unwrap_or(0);
        let (rows, cols, pair) = (num("rows"), num("cols"), num("pair").max(1));
        let mut grid = vec![vec![String::from("·"); cols]; rows];
        for (i, s) in seats.iter().enumerate() {
            let rc = s.as_arr().unwrap_or(&[]);
            if let (Some(r), Some(c)) = (rc.first().and_then(Json::as_usize), rc.get(1).and_then(Json::as_usize)) {
                if r < rows && c < cols {
                    grid[r][c] = names.get(i).cloned().unwrap_or_default();
                }
            }
        }
        let wide = |s: &str| s.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum::<usize>();
        let w = grid.iter().flatten().map(|s| wide(s)).max().unwrap_or(2).max(4);
        out.push_str(&format!("{:^width$}\n", "[교탁]", width = cols * (w + 1) + cols / pair * 2));
        for row in &grid {
            for (c, s) in row.iter().enumerate() {
                if c > 0 && c % pair == 0 {
                    out.push_str("  ");
                }
                out.push_str(s);
                out.push_str(&" ".repeat(w + 1 - wide(s)));
            }
            out.push('\n');
        }
    } else if let Some(groups) = res.get("groups").and_then(Json::as_arr) {
        let g = groups.iter().filter_map(Json::as_usize).max().map_or(0, |m| m + 1);
        for k in 0..g {
            let members: Vec<&str> =
                groups.iter().enumerate().filter(|(_, x)| x.as_usize() == Some(k)).map(|(i, _)| names.get(i).map_or("?", |s| s.as_str())).collect();
            out.push_str(&format!("{}모둠: {}\n", k + 1, members.join(", ")));
        }
    }
    out
}

fn report(res: &Json) -> String {
    let mut out = String::new();
    for c in res.get("checks").and_then(Json::as_arr).unwrap_or(&[]) {
        let ok = c.get("ok").and_then(Json::as_bool).unwrap_or(false);
        out.push_str(&format!("  {} {}\n", if ok { "✓" } else { "✗" }, c.get("label").and_then(Json::as_str).unwrap_or("")));
    }
    if let Some(Json::Obj(b)) = res.get("balance") {
        for (k, v) in b {
            let good = v.get("good").and_then(Json::as_usize).unwrap_or(0);
            let total = v.get("total").and_then(Json::as_usize).unwrap_or(0);
            let what = if k == "gender" { "성별" } else { "수준" };
            let unit = if res.get("groups").is_some() { "모둠이 고름" } else { "짝이 서로 다름" };
            out.push_str(&format!("  · {what}: {total}개 중 {good}개 {unit}\n"));
        }
    }
    out
}

fn run() -> Result<u8, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("{USAGE}");
        return Ok(2);
    }
    if let Some(bad) = args.iter().find(|a| a.starts_with("--") && !KNOWN.contains(&a.as_str())) {
        cli::usage_error(format_args!("unknown option '{bad}'"));
    }
    let pos: Vec<&String> = args.iter().skip(1).filter(|a| !a.starts_with("--")).collect();
    let flag = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let has = |k: &str| args.iter().any(|a| a == k);
    match args[0].as_str() {
        "solve" => {
            let path = pos.first().ok_or("solve needs PROBLEM.json")?;
            let text = String::from_utf8(read(path)?).map_err(|_| "PROBLEM.json is not UTF-8")?;
            let mut problem = json::parse(&text)?;
            if let Some(s) = flag("--seed") {
                set(&mut problem, "seed", Json::Num(s.parse::<f64>().map_err(|_| "--seed: a number")?));
            }
            if let Some(s) = flag("--effort") {
                set(&mut problem, "effort", Json::Num(s.parse::<f64>().map_err(|_| "--effort: a number")?));
            }
            let mut ptext = String::new();
            json::write(&mut ptext, &problem);
            let out = seatplan::run("solve", ptext.as_bytes(), b"");
            let res = meta(&out)?;
            let status = res.get("status").and_then(Json::as_str).unwrap_or("");
            if has("--json") {
                // One line (CLI.md): rules that cannot hold together, or no
                // seating found in time, are the findings.
                let mut found = Vec::new();
                if status == "conflict" {
                    let c = res.get("conflict").cloned().unwrap_or(Json::Null);
                    let labels: Vec<&str> = c
                        .get("rules")
                        .and_then(Json::as_arr)
                        .unwrap_or(&[])
                        .iter()
                        .filter_map(|r| r.get("label").and_then(Json::as_str))
                        .collect();
                    let mut msg = format!("이 조건들은 함께 지킬 수 없어요: {}", labels.join(", "));
                    if let Some(r) = c.get("reason").and_then(Json::as_str) {
                        msg = format!("{msg} ({r})");
                    }
                    found.push(cli::finding_json("seatplan/rules-clash", "high", &msg));
                } else if status == "unknown" {
                    found.push(cli::finding_json("seatplan/out-of-time", "medium", "정한 작업량 안에 배치를 찾지 못했어요"));
                }
                println!("{}", cli::json_line(path, status == "placed", &found, &out.meta));
            }
            for w in res.get("warnings").and_then(Json::as_arr).unwrap_or(&[]) {
                eprintln!("note: {}", w.as_str().unwrap_or(""));
            }
            match status {
                "placed" => {
                    if !has("--json") {
                        print!("{}", chart(&problem, &res));
                        print!("{}", report(&res));
                        let opt = res.get("optimal").and_then(Json::as_bool);
                        if opt == Some(false) {
                            println!("  · 시간 안에 찾은 가장 나은 배치예요 (--effort를 늘리면 더 찾아요)");
                        }
                    }
                    let mut body = format!("{{\"problem\":{ptext},\"result\":");
                    json::write(&mut body, &res);
                    if let Some(t) = flag("--title") {
                        body.push_str(",\"title\":");
                        json::push_str(&mut body, &t);
                    }
                    if let Some(d) = flag("--saved") {
                        body.push_str(",\"saved\":");
                        json::push_str(&mut body, &d);
                    }
                    if let Some(d) = flag("--desk") {
                        body.push_str(",\"desk\":");
                        json::push_str(&mut body, &d);
                    }
                    body.push('}');
                    if let Some(out) = flag("--xlsx") {
                        let o = seatplan::run("xlsx", body.as_bytes(), b"");
                        meta(&o)?;
                        std::fs::write(&out, &o.data).map_err(|e| format!("{out}: {e}"))?;
                        eprintln!("wrote {out} ({} bytes)", o.data.len());
                    }
                    if let Some(out) = flag("--record") {
                        let o = seatplan::run("record", body.as_bytes(), b"");
                        meta(&o)?;
                        std::fs::write(&out, &o.data).map_err(|e| format!("{out}: {e}"))?;
                        eprintln!("wrote {out}");
                    }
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
                        println!("정한 작업량 안에 배치를 찾지 못했어요 (--effort를 늘려 보세요)");
                    }
                    Ok(3)
                }
                _ => Err(res.get("error").and_then(Json::as_str).unwrap_or("unexpected answer").to_string()),
            }
        }
        "check" => {
            let (Some(pp), Some(rp)) = (pos.first(), pos.get(1)) else { return Err("check needs PROBLEM.json RESULT.json".into()) };
            let p = String::from_utf8(read(pp)?).map_err(|_| "not UTF-8")?;
            let r = String::from_utf8(read(rp)?).map_err(|_| "not UTF-8")?;
            let body = format!("{{\"problem\":{p},\"result\":{r}}}");
            let res = meta(&seatplan::run("check", body.as_bytes(), b""))?;
            for s in res.get("structure").and_then(Json::as_arr).unwrap_or(&[]) {
                println!("  ✗ {}", s.as_str().unwrap_or(""));
            }
            print!("{}", report(&res));
            Ok(if res.get("hard_ok").and_then(Json::as_bool) == Some(true) { 0 } else { 1 })
        }
        "roster" => {
            let path = pos.first().ok_or("roster needs FILE")?;
            let o = seatplan::run("roster", &read(path)?, b"");
            meta(&o)?;
            println!("{}", o.meta);
            Ok(0)
        }
        "load" => {
            let path = pos.first().ok_or("load needs RECORD.json")?;
            let o = seatplan::run("load", &read(path)?, b"");
            meta(&o)?;
            println!("{}", o.meta);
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
            eprintln!("seatplan: {e}");
            ExitCode::from(2)
        }
    }
}
