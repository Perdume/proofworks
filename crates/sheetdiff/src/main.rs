//! `sheetdiff OLD NEW`: what changed between two versions of a list.
//! Follows the repository's command-line rules (CLI.md).
use sheetdiff::{KeyChoice, Options, Pick, compare, comparison_json, report_csv, report_xlsx};
use std::process::ExitCode;

// formatted as scripts/cli_std.rs, not with this crate's rustfmt.toml
#[rustfmt::skip]
#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "sheetdiff: 엑셀·CSV 명단의 옛 판과 새 판 비교

사용법: sheetdiff [선택] 옛판.xlsx 새판.xlsx

  파일은 .xlsx, .xlsm, .csv, .tsv, .txt(한글 인코딩 무엇이든). 둘 중 하나는
  - 로 주면 표준입력에서 읽는다. -로 시작하는 파일 이름은 -- 뒤에 준다.

  --key 열이름[,열이름]   이 열(들)로 줄을 짝지어 비교 (기본: 알아서 고름)
  --order                 키 없이 줄 순서로 비교
  --sheet-a N, --sheet-b N    시트 번호 (1부터)
  --header-a N, --header-b N  머리글 행 번호 (1부터, 기본: 알아서 찾음)
  --exact                 공백·천 단위 쉼표도 그대로 비교
  --ignore-case           대소문자 무시
  --any-order             (키 없이) 줄 순서가 바뀐 것은 무시
  --xlsx 파일             비교 보고서 .xlsx 저장
  --csv 파일              비교 결과 CSV 저장
  --json                  결과를 JSON 한 줄로 출력: input(두 파일), ok(같음), findings(바뀐
                          종류마다 하나), 그 뒤에 화면이 받는 비교 결과
  -h, --help              이 도움말
  -V, --version           버전

종료 코드: 0 같음, 1 다름, 2 사용 오류 또는 읽을 수 없는 파일";

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        // two files are always needed: never wait on a terminal
        eprintln!("{USAGE}");
        return ExitCode::from(cli::EXIT_USAGE as u8);
    }
    match real(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(cli::EXIT_FAIL as u8),
        Err(e) => cli::fatal(e),
    }
}

fn num(v: Option<&String>, what: &str) -> usize {
    match v.and_then(|s| s.parse::<usize>().ok()).filter(|n| *n >= 1) {
        Some(n) => n - 1,
        None => cli::usage_error(format_args!("{what}에는 1 이상의 번호를 주세요")),
    }
}

fn value<'a>(v: Option<&'a String>, what: &str) -> &'a String {
    v.unwrap_or_else(|| cli::usage_error(format_args!("{what}")))
}

fn real(args: &[String]) -> Result<bool, String> {
    let mut files = Vec::new();
    let mut o = Options::default();
    let (mut xlsx, mut csv, mut json) = (None, None, false);
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let next = args.get(i + 1);
        match a {
            "--" => {
                files.extend(args[i + 1..].iter().cloned());
                break;
            }
            "--key" => {
                let v = value(next, "--key 뒤에 열 이름을 주세요");
                o.key = KeyChoice::Names(v.split(',').map(|s| s.trim().to_string()).collect());
                i += 1;
            }
            "--order" => o.key = KeyChoice::Order,
            "--sheet-a" => {
                o.a = Pick { sheet: Some(num(next, "--sheet-a")), ..o.a };
                i += 1;
            }
            "--sheet-b" => {
                o.b = Pick { sheet: Some(num(next, "--sheet-b")), ..o.b };
                i += 1;
            }
            "--header-a" => {
                o.a = Pick { header: Some(num(next, "--header-a")), ..o.a };
                i += 1;
            }
            "--header-b" => {
                o.b = Pick { header: Some(num(next, "--header-b")), ..o.b };
                i += 1;
            }
            "--exact" => {
                o.diff.trim = false;
                o.diff.number_commas = false;
            }
            "--ignore-case" => o.diff.ignore_case = true,
            "--any-order" => o.diff.ignore_row_order = true,
            "--xlsx" => {
                xlsx = Some(value(next, "--xlsx 뒤에 파일 이름을 주세요").clone());
                i += 1;
            }
            "--csv" => {
                csv = Some(value(next, "--csv 뒤에 파일 이름을 주세요").clone());
                i += 1;
            }
            "--json" => json = true,
            s => {
                cli::reject_option(s);
                files.push(s.to_string());
            }
        }
        i += 1;
    }
    if files.len() != 2 {
        cli::usage_error(format_args!("파일 두 개(옛 판, 새 판)를 주세요 (받은 파일 {}개)", files.len()));
    }
    if files[0] == "-" && files[1] == "-" {
        cli::usage_error("표준입력(-)은 두 파일 중 하나에만 쓸 수 있어요");
    }
    let read = |p: &str| if p == "-" { Ok(cli::read_stdin(USAGE)) } else { std::fs::read(p).map_err(|e| format!("{p}: {e}")) };
    let (a, b) = (read(&files[0])?, read(&files[1])?);
    let base = |p: &str| {
        if p == "-" {
            return "표준입력".to_string();
        }
        std::path::Path::new(p).file_name().map_or(p.to_string(), |n| n.to_string_lossy().into_owned())
    };
    o.name_a = base(&files[0]);
    o.name_b = base(&files[1]);
    o.limit = usize::MAX;
    let c = compare(&a, &b, &o).map_err(|p| p.message)?;
    if let Some(p) = xlsx {
        std::fs::write(&p, report_xlsx(&c)).map_err(|e| format!("{p}: {e}"))?;
    }
    if let Some(p) = csv {
        std::fs::write(&p, report_csv(&c)).map_err(|e| format!("{p}: {e}"))?;
    }
    let s = c.summary();
    let same = s.added + s.removed + s.changed_rows == 0;
    if json {
        let cols = &c.diff.columns;
        let mut found = Vec::new();
        let mut add = |n: usize, rule: &str, sev: &str, msg: String| {
            if n > 0 {
                found.push(cli::finding_with(&format!("sheetdiff/{rule}"), sev, &msg, &format!("\"count\":{n}")));
            }
        };
        add(cols.added.len(), "columns-added", "medium", format!("새 판에 생긴 열 {}개", cols.added.len()));
        add(cols.removed.len(), "columns-removed", "medium", format!("새 판에서 없어진 열 {}개", cols.removed.len()));
        add(s.added, "rows-added", "medium", format!("추가 {}줄", s.added));
        add(s.removed, "rows-removed", "medium", format!("삭제 {}줄", s.removed));
        add(s.changed_rows, "rows-changed", "medium", format!("바뀐 줄 {} (칸 {})", s.changed_rows, s.changed_cells));
        add(s.moved, "rows-moved", "low", format!("자리만 옮긴 줄 {}", s.moved));
        add(s.dup_keys, "duplicate-keys", "high", format!("키가 겹치는 값 {}개: 짝이 틀릴 수 있어요", s.dup_keys));
        add(s.blank_keys, "blank-keys", "medium", format!("키가 빈 줄 {}", s.blank_keys));
        println!("{}", cli::json_line_all(&files, same, &found, &comparison_json(&c)));
    } else {
        let basis = if c.key.is_empty() {
            "줄 순서대로 비교".to_string()
        } else {
            format!(
                "키 열: {}",
                c.key.iter().map(|&k| c.a.table.header.get(k).cloned().unwrap_or_default()).collect::<Vec<_>>().join(" + ")
            )
        };
        println!("{} → {} ({basis})", o.name_a, o.name_b);
        println!("추가 {}줄, 삭제 {}줄, 바뀐 줄 {} (칸 {}), 그대로 {}줄", s.added, s.removed, s.changed_rows, s.changed_cells, s.same);
        if s.dup_keys > 0 {
            println!("주의: 키가 겹치는 값이 {}개 있어요", s.dup_keys);
        }
    }
    Ok(same)
}
