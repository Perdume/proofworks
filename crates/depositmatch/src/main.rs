//! `depositmatch` command line.
use depositmatch::{Decision, Error, Options, json, report};
use std::process::ExitCode;

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "depositmatch: 통장 입금 내역을 명단과 맞춰 봐요 (입금 대조)

사용법:
  depositmatch [선택] <거래내역> <명단>     대조하고 안 낸 사람, 확인할 입금을 알려 줌
  depositmatch --inspect [--json] <거래내역> [<명단>]
                                          파일에서 찾은 머리글 줄과 열만 보여 줌
  depositmatch -h | --help                이 도움말
  depositmatch -V | --version             판 번호

<거래내역>: 은행에서 받은 .xls(옛 엑셀, HTML, 엑셀 2003 XML)·.xlsx·.csv·.txt
<명단>: 이름(과 낼 돈, 입금자명)이 있는 .xlsx·.xls·.csv·.txt, 한 줄에 이름 하나도 됨

선택:
  --amount N              명단에 금액이 없을 때 모두가 낼 돈
  --decide 행=명단행[+명단행...][,...]
                          확인 필요 입금을 직접 정함 (명단행 0 = 관계없음)
  --no-fuzzy              약한 후보(성을 뺀 이름, 잘린 이름, 비슷한 이름)를 찾지 않음
  --opts JSON             웹 화면과 같은 선택 JSON (README의 Options)
  -o 결과.xlsx            대조 결과 엑셀 (요약, 명단별, 입금별)
  --roster-out 명단.xlsx  직접 정한 입금의 입금자명을 기억한 명단
  --json                  JSON 한 줄: input, ok, findings, 그 뒤에 웹 화면과 같은 결과 전부

종료 코드: 0 모두 냈고 확인할 입금이 없음, 1 안 냄·덜 냄·더 냄·확인 필요나 읽지 못한 입금·낼 돈이 있거나
파일을 읽을 수 없음, 2 사용 오류(모르는 선택, 인자 수)·파일 없음";

struct Fail(u8, String);

fn take(args: &mut Vec<String>, flag: &str) -> Result<Option<String>, Fail> {
    match args.iter().position(|a| a == flag) {
        None => Ok(None),
        Some(i) if i + 1 < args.len() => {
            let v = args.remove(i + 1);
            args.remove(i);
            Ok(Some(v))
        }
        Some(_) => Err(Fail(2, format!("{flag} needs a value"))),
    }
}

fn flag(args: &mut Vec<String>, f: &str) -> bool {
    match args.iter().position(|a| a == f) {
        Some(i) => {
            args.remove(i);
            true
        }
        None => false,
    }
}

fn read(p: &str) -> Result<Vec<u8>, Fail> {
    if p == "-" {
        use std::io::Read;
        let mut v = Vec::new();
        std::io::stdin().read_to_end(&mut v).map_err(|e| Fail(2, format!("-: {e}")))?;
        return Ok(v);
    }
    std::fs::read(p).map_err(|e| Fail(2, format!("{p}: {e}")))
}

fn decisions(s: &str) -> Result<Vec<Decision>, Fail> {
    let bad = || Fail(2, format!("--decide: '{s}' is not 행=명단행[+명단행...][,...]"));
    let mut out = Vec::new();
    for part in s.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let (row, to) = part.split_once('=').ok_or_else(bad)?;
        let row: usize = row.trim().parse().map_err(|_| bad())?;
        let mut list = Vec::new();
        for t in to.split('+') {
            let n: usize = t.trim().parse().map_err(|_| bad())?;
            if n > 0 {
                list.push(n);
            }
        }
        out.push(Decision { row, to: list });
    }
    Ok(out)
}

fn write(path: &str, bytes: &[u8]) -> Result<(), Fail> {
    std::fs::write(path, bytes).map_err(|e| Fail(2, format!("{path}: {e}")))
}

/// A file the tool cannot use: exit 1, with --json its line (`ok` false and the error).
fn rejected(e: Error, inputs: &[String], as_json: bool) -> Fail {
    if as_json {
        let f = cli::finding_json(&format!("depositmatch/{}", e.code.replace('_', "-")), "high", &e.message);
        println!("{}", cli::json_line_all(inputs, false, &[f], &report::error(&e).to_string()));
    }
    Fail(1, e.message)
}

fn run(mut args: Vec<String>) -> Result<u8, Fail> {
    let as_json = flag(&mut args, "--json");
    let inspect = flag(&mut args, "--inspect");
    let no_fuzzy = flag(&mut args, "--no-fuzzy");
    let amount = take(&mut args, "--amount")?;
    let decide = take(&mut args, "--decide")?;
    let opts_text = take(&mut args, "--opts")?;
    let out = take(&mut args, "-o")?;
    let roster_out = take(&mut args, "--roster-out")?;
    if let Some(i) = args.iter().position(|a| a == "--") {
        args.remove(i);
    } else if let Some(a) = args.iter().find(|a| a.starts_with('-') && a.len() > 1) {
        return Err(Fail(2, format!("unknown option '{a}'\nTry 'depositmatch --help'.")));
    }
    let mut o = match &opts_text {
        Some(t) => Options::from_json(t).map_err(|e| Fail(2, format!("--opts: {e}")))?,
        None => Options::default(),
    };
    if let Some(a) = amount {
        let n = depositmatch::table::amount_text(&a).filter(|n| *n > 0);
        o.amount = Some(n.ok_or_else(|| Fail(2, String::from("--amount needs a positive number")))?);
    }
    if let Some(d) = decide {
        o.decide.extend(decisions(&d)?);
    }
    if no_fuzzy {
        o.fuzzy = false;
    }
    if inspect {
        if args.is_empty() || args.len() > 2 {
            return Err(Fail(2, format!("--inspect needs one or two files\nTry 'depositmatch --help'.")));
        }
        let st = depositmatch::statement(&read(&args[0])?, &o);
        let ro = match args.get(1) {
            Some(p) => Some(depositmatch::roster(&read(p)?, &o)),
            None => None,
        };
        let ok = st.is_ok() && ro.as_ref().is_none_or(Result::is_ok);
        let mut findings = Vec::new();
        if let Err(e) = &st {
            findings.push(cli::finding_json("depositmatch/statement", "high", &e.message));
        }
        if let Some(Err(e)) = &ro {
            findings.push(cli::finding_json("depositmatch/roster", "high", &e.message));
        }
        let rep = report::inspect(Some(st), ro);
        if as_json {
            println!("{}", cli::json_line_all(&args, ok, &findings, &rep.to_string()));
        } else {
            print_inspect(&rep);
        }
        return Ok(u8::from(!ok));
    }
    if args.len() != 2 {
        return Err(Fail(2, String::from("두 파일이 필요해요: <거래내역> <명단>\nTry 'depositmatch --help'.")));
    }
    let (sb, rb) = (read(&args[0])?, read(&args[1])?);
    let run = depositmatch::run(&sb, &rb, &o).map_err(|e| rejected(e, &args, as_json))?;
    if let Some(p) = &out {
        write(p, &report::xlsx(&run).map_err(|e| Fail(1, e.message))?)?;
    }
    if let Some(p) = &roster_out {
        let (bytes, added) = report::roster_xlsx(&run).map_err(|e| Fail(1, e.message))?;
        write(p, &bytes)?;
        if !as_json {
            eprintln!("{p}: 입금자명 {added}개를 더했어요");
        }
    }
    let ok = run.all_clear();
    let findings = report::findings(&run);
    if as_json {
        let f: Vec<String> = findings.iter().map(|(r, s, m)| cli::finding_json(r, s, m)).collect();
        println!("{}", cli::json_line_all(&args, ok, &f, &report::matched(&run).to_string()));
    } else {
        let s = &run.matched.summary;
        let unknown = if s.unknown > 0 { format!(", 모름 {}", s.unknown) } else { String::new() };
        println!(
            "명단 {}명: 냄 {}, 덜 냄 {}, 더 냄 {}, 안 냄 {}{unknown}",
            s.people, s.paid, s.short, s.over, s.unpaid
        );
        let unread = match run.statement.unread.len() {
            0 => String::new(),
            n => format!("; 읽지 못한 줄 {n}"),
        };
        println!(
            "입금 {}건: 확실 {}, 확인 필요 {}, 모르는 입금 {}, 관계없음 {}{unread}",
            s.deposits, s.sure, s.check, s.none, s.skip
        );
        for (_, _, m) in &findings {
            println!("  {m}");
        }
    }
    Ok(u8::from(!ok))
}

fn print_inspect(rep: &json::Json) {
    for (label, key) in [("거래내역", "statement"), ("명단", "roster")] {
        let Some(v) = rep.get(key) else { continue };
        if matches!(v, json::Json::Null) {
            continue;
        }
        if let Some(e) = v.get("message").and_then(json::Json::as_str) {
            println!("{label}: {e}");
            continue;
        }
        println!("{label}: {}", v.to_string());
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = cli::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "-V" || a == "--version") {
        println!("depositmatch {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    if args.is_empty() {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    match run(args) {
        Ok(code) => ExitCode::from(code),
        Err(Fail(code, msg)) => {
            eprintln!("depositmatch: {msg}");
            ExitCode::from(code)
        }
    }
}
