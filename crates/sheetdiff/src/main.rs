//! `sheetdiff OLD NEW`: what changed between two versions of a list.
use sheetdiff::{KeyChoice, Options, Pick, compare, comparison_json, report_csv, report_xlsx};
use std::process::ExitCode;

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "사용법: sheetdiff 옛판.xlsx 새판.xlsx [선택]

  --key 열이름[,열이름]   이 열(들)로 줄을 짝지어 비교 (기본: 알아서 고름)
  --order                 키 없이 줄 순서로 비교
  --sheet-a N, --sheet-b N    시트 번호 (1부터)
  --header-a N, --header-b N  머리글 행 번호 (1부터, 기본: 알아서 찾음)
  --exact                 공백·천 단위 쉼표도 그대로 비교
  --ignore-case           대소문자 무시
  --any-order             (키 없이) 줄 순서가 바뀐 것은 무시
  --xlsx 파일             비교 보고서 .xlsx 저장
  --csv 파일              비교 결과 CSV 저장
  --json                  결과를 JSON으로 출력

종료 코드: 0 같음, 1 다름, 2 오류";

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match real(&args) {
        Ok(same) => {
            if same {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(e) => {
            eprintln!("sheetdiff: {e}");
            ExitCode::from(2)
        }
    }
}

fn num(v: Option<&String>, what: &str) -> Result<usize, String> {
    v.and_then(|s| s.parse::<usize>().ok()).filter(|n| *n >= 1).map(|n| n - 1).ok_or_else(|| format!("{what}에는 1 이상의 번호를 주세요"))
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
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(true);
            }
            "--key" => {
                let v = next.ok_or("--key 뒤에 열 이름을 주세요")?;
                o.key = KeyChoice::Names(v.split(',').map(|s| s.trim().to_string()).collect());
                i += 1;
            }
            "--order" => o.key = KeyChoice::Order,
            "--sheet-a" => {
                o.a = Pick { sheet: Some(num(next, "--sheet-a")?), ..o.a };
                i += 1;
            }
            "--sheet-b" => {
                o.b = Pick { sheet: Some(num(next, "--sheet-b")?), ..o.b };
                i += 1;
            }
            "--header-a" => {
                o.a = Pick { header: Some(num(next, "--header-a")?), ..o.a };
                i += 1;
            }
            "--header-b" => {
                o.b = Pick { header: Some(num(next, "--header-b")?), ..o.b };
                i += 1;
            }
            "--exact" => {
                o.diff.trim = false;
                o.diff.number_commas = false;
            }
            "--ignore-case" => o.diff.ignore_case = true,
            "--any-order" => o.diff.ignore_row_order = true,
            "--xlsx" => {
                xlsx = Some(next.ok_or("--xlsx 뒤에 파일 이름을 주세요")?.clone());
                i += 1;
            }
            "--csv" => {
                csv = Some(next.ok_or("--csv 뒤에 파일 이름을 주세요")?.clone());
                i += 1;
            }
            "--json" => json = true,
            s if s.starts_with("--") => return Err(format!("모르는 선택 {s}\n\n{USAGE}")),
            s => files.push(s.to_string()),
        }
        i += 1;
    }
    if files.len() != 2 {
        return Err(format!("파일 두 개(옛 판, 새 판)를 주세요\n\n{USAGE}"));
    }
    let read = |p: &str| std::fs::read(p).map_err(|e| format!("{p}: {e}"));
    let (a, b) = (read(&files[0])?, read(&files[1])?);
    let base = |p: &str| std::path::Path::new(p).file_name().map_or(p.to_string(), |n| n.to_string_lossy().into_owned());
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
    if json {
        println!("{}", comparison_json(&c));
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
    Ok(s.added + s.removed + s.changed_rows == 0)
}
