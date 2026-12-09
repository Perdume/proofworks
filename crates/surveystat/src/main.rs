//! `surveystat`: survey answers (CSV) into tables. See `--help`.
#[path = "cli_std.rs"]
mod cli;

use std::process::exit;
use surveystat::{ColumnOptions, Kind, Table, apply_settings, bar_list, column_ref, findings, json, questions};

const USAGE: &str = "\
surveystat — 설문 응답 정리: 문항 유형 추정, 체크박스 나누기, 빈도·평균, 교차표, 자유 응답

사용법:
  surveystat [옵션] <응답.csv>...     ('-'는 표준입력, 파일이 없으면 파이프로 받은 표준입력)

  CSV는 UTF-8만 받는다(앞의 BOM은 괜찮다). 첫 줄이 문항 제목, 다음 줄부터 한 사람씩.
  구글 설문지·네이버 폼의 응답 내보내기 모양을 그대로 읽는다.

옵션:
  --types <파일>       문항 설정 JSON: {\"3\": \"check\", \"학년\": {\"choices\": [\"1학년\", \"2학년\"]},
                       \"q5\": {\"scale\": [\"매우 그렇다\", \"그렇다\"], \"reverse\": true}}
  --kind <열>=<유형>   유형 지정: single, check, likert, scale, grid, number, text, date, timestamp
  --options <열>=a|b   보기 목록(설문지 편집 화면 순서). 목록에 없는 응답은 '기타 응답'으로 따로 센다
  --scale <열>=a|b     척도 보기, 높은 점수부터 (매우 그렇다|그렇다|보통이다|… → 5…1)
  --reverse <열>       척도 점수를 거꾸로 (1…n)
  --by <열>            그룹 문항(예: 학년): 다른 문항마다 교차표(행 비율, 척도면 그룹별 평균)
  --longest            자유 응답을 긴 것부터 (기본은 원래 순서)
  --json               입력마다 JSON 한 줄: input, ok, findings, respondents, questions, grids, cross
  -h, --help           이 도움말
  -V, --version        버전

  <열>은 열 번호(1부터, q3도 됨), 제목 그대로, 또는 한 제목에만 든 글자.

비율의 분모는 그 문항에 답한 사람 수이고, 무응답은 따로 센다. 체크박스는 응답자 기준과
응답(고른 보기 수) 기준 비율을 둘 다 준다. 비율은 소수 한 자리, 평균은 소수 둘째 자리이며
0.5는 위로 올린다.

종료 코드:
  0  모든 입력을 정리함
  1  읽을 수 없는 입력이 있음 (UTF-8 아님, 닫히지 않은 따옴표, 빈 파일, 없는 열을 가리킨 설정)
  2  사용 오류, 파일을 열 수 없음
";

struct Args {
    types: Option<String>,
    sets: Vec<(String, String, String)>, // (option, column, value)
    by: Option<String>,
    longest: bool,
    json: bool,
    inputs: Vec<String>,
}

fn parse_args() -> Args {
    let mut a = Args { types: None, sets: Vec::new(), by: None, longest: false, json: false, inputs: Vec::new() };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        if arg == "--" {
            a.inputs.extend(it.by_ref());
            break;
        }
        let (name, inline) = match arg.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n.to_string(), Some(v.to_string())),
            _ => (arg.clone(), None),
        };
        let mut value = |what: &str| -> String {
            inline
                .clone()
                .or_else(|| it.next())
                .unwrap_or_else(|| cli::usage_error(format_args!("{name} needs {what}")))
        };
        match name.as_str() {
            "--json" if inline.is_none() => a.json = true,
            "--longest" if inline.is_none() => a.longest = true,
            "--types" => a.types = Some(value("a file")),
            "--by" => a.by = Some(value("a column")),
            "--reverse" => a.sets.push(("reverse".into(), value("a column"), String::new())),
            "--kind" | "--options" | "--scale" => {
                let v = value("<column>=<value>");
                let Some((col, val)) = v.split_once('=') else {
                    cli::usage_error(format_args!("{name} wants <column>=<value>, got '{v}'"))
                };
                if name == "--kind" && Kind::from_id(val.trim()).is_none() {
                    cli::usage_error(format_args!(
                        "unknown kind '{val}' (single, check, likert, scale, grid, number, text, date, timestamp)"
                    ));
                }
                a.sets.push((name[2..].to_string(), col.to_string(), val.to_string()));
            }
            _ => {
                cli::reject_option(&arg);
                a.inputs.push(arg);
            }
        }
    }
    a
}

/// Column settings for one table, or why they do not fit it.
fn settings(header: &[String], a: &Args, types: Option<&json::Json>) -> Result<Vec<ColumnOptions>, String> {
    let mut opts = vec![ColumnOptions::default(); header.len()];
    if let Some(t) = types {
        apply_settings(header, &mut opts, t)?;
    }
    for (what, col, val) in &a.sets {
        let c = column_ref(header, col)?;
        match what.as_str() {
            "kind" => opts[c].kind = Kind::from_id(val.trim()),
            "options" => opts[c].choices = Some(bar_list(val)),
            "scale" => opts[c].scale = Some(bar_list(val)),
            _ => opts[c].reverse = true,
        }
    }
    Ok(opts)
}

fn read_input(path: &str) -> Vec<u8> {
    if path == "-" {
        return cli::read_stdin(USAGE);
    }
    std::fs::read(path).unwrap_or_else(|e| cli::fatal(format_args!("cannot read {path}: {e}")))
}

fn main() {
    cli::std_flags(USAGE);
    let mut a = parse_args();
    if a.inputs.is_empty() {
        cli::stdin_or_usage(USAGE);
        a.inputs.push("-".into());
    }
    let types = a.types.as_ref().map(|p| {
        let raw = std::fs::read(p).unwrap_or_else(|e| cli::fatal(format_args!("cannot read {p}: {e}")));
        let text = String::from_utf8(raw).unwrap_or_else(|_| cli::usage_error(format_args!("{p}: not UTF-8")));
        json::parse(&text).unwrap_or_else(|e| cli::usage_error(format_args!("{p}: {e}")))
    });
    let mut bad = false;
    let many = a.inputs.len() > 1;
    for path in &a.inputs {
        let raw = read_input(path);
        let result = String::from_utf8(raw)
            .map_err(|_| {
                "not UTF-8: save the CSV as UTF-8 first (other encodings are read by the surveyreport page)".to_string()
            })
            .and_then(|t| Table::from_csv(&t).map_err(|e| e.to_string()))
            .and_then(|t| {
                let opts = settings(&t.header, &a, types.as_ref())?;
                let by = a.by.as_ref().map(|b| column_ref(&t.header, b)).transpose()?;
                Ok((t, opts, by))
            });
        let (table, opts, by) = match result {
            Ok(x) => x,
            Err(e) => {
                bad = true;
                if a.json {
                    println!("{}", cli::json_line(path, false, &[], &format!("{{\"error\":{}}}", cli::json_str(&e))));
                } else {
                    eprintln!("{}: {path}: {e}", cli::NAME);
                }
                continue;
            }
        };
        let qs = questions(&table, &opts);
        if a.json {
            let fs: Vec<String> = findings(&table, &qs)
                .iter()
                .map(|f| cli::finding_with(f.rule, f.severity, &f.message, &format!("\"column\":{}", f.column)))
                .collect();
            let fields = surveystat::report_json_fields(&table, &qs, by, a.longest);
            println!("{}", cli::json_line(path, true, &fs, &format!("{{{fields}}}")));
        } else {
            if many {
                println!("== {path}");
            }
            print!("{}", surveystat::report_text(&table, &qs, by, a.longest));
            if many {
                println!();
            }
        }
    }
    exit(if bad { cli::EXIT_FAIL } else { cli::EXIT_OK });
}
