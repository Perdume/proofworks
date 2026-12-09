//! `surveyreport 응답.csv -o 보고서.hwpx`: a survey export in, a report out.
//! Follows the repository's command-line rules (CLI.md).
use std::process::ExitCode;
use surveyreport::surveystat::{self, ColumnOptions, Kind};
use surveyreport::{Format, Settings, TextMode, analysis_json, analyze, columns_json, groupable, paste_list, prepare, report};

// formatted as scripts/cli_std.rs, not with this crate's rustfmt.toml
#[rustfmt::skip]
#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "surveyreport: 설문 결과 보고서 (문항별 표·막대·교차표를 한글·워드·엑셀로)

사용법: surveyreport [선택] 응답.csv|응답.xlsx

  구글 설문지·네이버 폼에서 내려받은 .csv(한글 인코딩 무엇이든)나 .xlsx를 읽는다.
  파일이 없으면 표준입력을 읽는다(-도 표준입력). -로 시작하는 파일 이름은 -- 뒤에 준다.
  아래에서 '열'은 문항 제목 그대로, 번호(1부터), 또는 제목의 한 부분(하나만 맞을 때)이다.
  같은 선택을 여러 번 줄 수 있다.

  문항:
  --type 열=종류          유형 바꾸기. 종류: single 객관식, check 체크박스, likert 말 척도,
                          scale 숫자 척도, grid 그리드, number 숫자, text 자유 응답,
                          date 날짜, timestamp 응답 시각
  --options 열=보기|보기  보기 목록 (설문지 편집 화면의 순서). 목록에 없는 응답은 '기타 응답'
  --scale 열=높음|…|낮음  척도 순서 (높은 점수부터, 예: 매우 그렇다|그렇다|보통이다|…)
  --reverse 열            척도 점수 방향 뒤집기
  --exclude 열            보고서에서 뺄 열 (이름·연락처·학번 열은 알아서 뺀다)
  --include 열            알아서 뺀 열을 보고서에 넣기
  --by 열                 교차 기준 문항 (예: 학년). 응답 5명 미만 집단은 '응답 적음'
  --hide-small            '응답 적음' 집단의 숫자 숨기기

  보고서:
  --title 제목            보고서 제목 (기본: 설문 결과 보고서)
  --org 기관              기관 이름
  --period 기간           조사 기간 (기본: 타임스탬프의 처음과 끝 날짜)
  --date YYYY-MM-DD       작성일
  --texts all|N|none      자유 응답을 전부, N개까지(기본 30), 또는 싣지 않음
  --longest               자유 응답을 긴 것부터
  -o 파일                 보고서 저장: .hwpx(한글), .docx(워드), .xlsx(엑셀). 여러 번 줄 수 있다
  --sheet N, --header N   시트 번호, 머리글 행 번호 (1부터)
  --json                  JSON 한 줄: input, ok, findings, 그 뒤에 columns, respondents,
                          period, masked, excluded, questions, items, cross
  -h, --help              이 도움말
  -V, --version           버전

  자유 응답과 기타 응답의 전화번호·주민번호·이메일·이름 등은 보고서에서 가린다(010-****-5678).

종료 코드: 0 확인할 것 없음, 1 확인할 것 있음(확실하지 않은 유형 추정, 쉼표가 든 것으로 본
  체크박스 보기), 2 사용 오류 또는 읽을 수 없는 파일";

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match real(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(cli::EXIT_FAIL as u8),
        Err(e) => cli::fatal(e),
    }
}

#[derive(Default)]
struct Args {
    file: Option<String>,
    types: Vec<(String, Kind)>,
    options: Vec<(String, Vec<String>)>,
    scales: Vec<(String, Vec<String>)>,
    reverse: Vec<String>,
    exclude: Vec<String>,
    include: Vec<String>,
    by: Option<String>,
    out: Vec<String>,
    json: bool,
}

fn assign(v: &str, name: &str) -> (String, String) {
    match v.split_once('=') {
        Some((a, b)) if !a.trim().is_empty() => (a.trim().to_string(), b.trim().to_string()),
        _ => cli::usage_error(format_args!("{name}: '{v}'는 '열=값' 모양이어야 해요")),
    }
}

fn parse(args: &[String], s: &mut Settings) -> Args {
    let mut a = Args::default();
    let mut it = args.iter();
    let mut rest = false;
    while let Some(x) = it.next() {
        if rest || x == "-" || !x.starts_with('-') {
            if a.file.replace(x.clone()).is_some() {
                cli::usage_error("파일은 하나만 주세요");
            }
            continue;
        }
        let mut val = |name: &str| -> String {
            it.next().cloned().unwrap_or_else(|| cli::usage_error(format_args!("{name}에 값이 필요해요")))
        };
        let num = |v: String, name: &str| -> usize {
            v.trim().parse().unwrap_or_else(|_| cli::usage_error(format_args!("{name}에는 수를 주세요")))
        };
        match x.as_str() {
            "--" => rest = true,
            "--json" => a.json = true,
            "--hide-small" => s.hide_small = true,
            "--longest" => s.longest_first = true,
            "--type" => {
                let (c, k) = assign(&val("--type"), "--type");
                let kind = Kind::from_id(&k).unwrap_or_else(|| {
                    cli::usage_error(format_args!(
                        "--type: 모르는 종류 '{k}' (single, check, likert, scale, grid, number, text, date, timestamp)"
                    ))
                });
                a.types.push((c, kind));
            }
            "--options" => {
                let (c, l) = assign(&val("--options"), "--options");
                a.options.push((c, paste_list(&l)));
            }
            "--scale" => {
                let (c, l) = assign(&val("--scale"), "--scale");
                a.scales.push((c, paste_list(&l)));
            }
            "--reverse" => a.reverse.push(val("--reverse")),
            "--exclude" => a.exclude.push(val("--exclude")),
            "--include" => a.include.push(val("--include")),
            "--by" => a.by = Some(val("--by")),
            "--title" => s.title = val("--title").trim().to_string(),
            "--org" => s.org = val("--org").trim().to_string(),
            "--period" => s.period = Some(val("--period").trim().to_string()).filter(|p| !p.is_empty()),
            "--date" => s.date = Some(val("--date").trim().to_string()),
            "--texts" => {
                s.texts = match val("--texts").trim() {
                    "all" => TextMode::All,
                    "none" => TextMode::None,
                    n => TextMode::Limit(
                        n.parse::<usize>().ok().filter(|&n| n > 0).unwrap_or_else(|| cli::usage_error("--texts는 all, none 또는 수예요")),
                    ),
                }
            }
            "-o" | "--output" => a.out.push(val("-o")),
            "--sheet" => s.sheet = Some(num(val("--sheet"), "--sheet").max(1) - 1),
            "--header" => s.header = Some(num(val("--header"), "--header").max(1) - 1),
            _ => cli::usage_error(format_args!("unknown option '{x}'")),
        }
    }
    for o in &a.out {
        if format_of(o).is_none() {
            cli::usage_error(format_args!("-o {o}: .hwpx, .docx, .xlsx 가운데 하나로 저장해요"));
        }
    }
    a
}

fn format_of(path: &str) -> Option<Format> {
    path.rsplit_once('.').and_then(|(_, e)| Format::from_id(e))
}

fn read_input(file: &Option<String>) -> Result<(String, Vec<u8>), String> {
    match file.as_deref() {
        None | Some("-") => {
            if file.is_none() {
                cli::stdin_or_usage(USAGE);
            }
            Ok(("-".into(), cli::read_stdin(USAGE)))
        }
        Some(f) => std::fs::read(f).map(|b| (f.to_string(), b)).map_err(|e| format!("{f}: {e}")),
    }
}

/// A column by title, number (from 1) or a part of one title.
fn column(names: &[String], want: &str, opt: &str) -> Result<usize, String> {
    if let Some(i) = names.iter().position(|n| n == want) {
        return Ok(i);
    }
    if let Ok(n) = want.trim().parse::<usize>() {
        if (1..=names.len()).contains(&n) {
            return Ok(n - 1);
        }
    }
    let hits: Vec<usize> = (0..names.len()).filter(|&i| names[i].contains(want)).collect();
    match hits.as_slice() {
        [i] => Ok(*i),
        [] => Err(format!("{opt}: '{want}' 열이 없어요")),
        _ => Err(format!("{opt}: '{want}'가 여러 열에 맞아요: {}", hits.iter().map(|&i| names[i].as_str()).collect::<Vec<_>>().join(", "))),
    }
}

fn real(args: &[String]) -> Result<bool, String> {
    let mut settings = Settings::default();
    let a = parse(args, &mut settings);
    let (input, bytes) = read_input(&a.file)?;
    let first = prepare(&bytes, &settings).map_err(|p| format!("{input}: {}", p.message))?;
    let names = first.data.table.header.clone();
    let n = names.len();
    settings.sheet = Some(first.data.sheet);
    settings.header = Some(first.data.header);
    settings.columns = vec![ColumnOptions::default(); n];
    settings.include = vec![None; n];
    for (c, k) in &a.types {
        settings.columns[column(&names, c, "--type")?].kind = Some(*k);
    }
    for (c, l) in &a.options {
        settings.columns[column(&names, c, "--options")?].choices = Some(l.clone());
    }
    for (c, l) in &a.scales {
        settings.columns[column(&names, c, "--scale")?].scale = Some(l.clone());
    }
    for c in &a.reverse {
        settings.columns[column(&names, c, "--reverse")?].reverse = true;
    }
    for c in &a.exclude {
        settings.include[column(&names, c, "--exclude")?] = Some(false);
    }
    for c in &a.include {
        settings.include[column(&names, c, "--include")?] = Some(true);
    }
    if let Some(b) = &a.by {
        settings.group = Some(column(&names, b, "--by")?);
    }
    if settings.title.is_empty() && input != "-" {
        // the file name without the form's export suffix
        let stem = std::path::Path::new(&input).file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
        let stem = stem.trim_end_matches("(응답)").trim_end_matches("(Responses)").trim().to_string();
        settings.title = stem.split(" - ").next().unwrap_or("").trim().to_string();
    }
    let s = prepare(&bytes, &settings).map_err(|e| format!("{input}: {}", e.message))?;
    if let Some(g) = settings.group {
        if !groupable(&s.questions[g]) {
            return Err(format!("--by: '{}'는 교차 기준으로 쓸 수 없어요 (객관식·척도·날짜 문항만)", names[g]));
        }
        if !s.include[g] {
            return Err(format!("--by: '{}'는 보고서에서 뺀 열이에요 (--include로 넣으세요)", names[g]));
        }
    }
    let an = analyze(&s);
    for o in &a.out {
        let f = format_of(o).unwrap_or(Format::Hwpx);
        let data = report::write(&s, &an, f).map_err(|e| e.message)?;
        std::fs::write(o, data).map_err(|e| format!("{o}: {e}"))?;
    }
    let findings = findings(&s, &an);
    let ok = findings.iter().all(|(sev, _, _)| *sev == "low");
    if a.json {
        let f: Vec<String> = findings.iter().map(|(sev, rule, msg)| cli::finding_json(rule, sev, msg)).collect();
        let analysis = analysis_json(&s, &an);
        let mut extra = format!("{{\"columns\":{},", columns_json(&s));
        extra.push_str(&analysis[1..]);
        if !a.out.is_empty() {
            extra.pop();
            extra.push_str(",\"written\":[");
            for (i, o) in a.out.iter().enumerate() {
                if i > 0 {
                    extra.push(',');
                }
                extra.push_str(&cli::json_str(o));
            }
            extra.push_str("]}");
        }
        println!("{}", cli::json_line(&input, ok, &f, &extra));
    } else {
        print_text(&input, &s, &an, &findings, &a.out);
    }
    Ok(ok)
}

fn findings(s: &surveyreport::Survey, a: &surveyreport::Analysis) -> Vec<(&'static str, &'static str, String)> {
    let mut v = Vec::new();
    for &c in &s.order {
        let q = &s.questions[c];
        if !q.forced && q.guess.confidence == surveystat::Confidence::Low {
            v.push((
                "medium",
                "surveyreport/check-kind",
                format!("'{}': {}(으)로 봤지만 확실하지 않아요 ({})", q.title, q.kind.label(), q.guess.reason),
            ));
        }
        if q.kind == Kind::Check && !q.given {
            for u in &q.unsure {
                v.push((
                    "medium",
                    "surveyreport/check-options",
                    format!(
                        "'{}': '{u}'를 쉼표가 든 보기 하나로 봤어요. 두 보기가 늘 같이 골렸을 수도 있어요 (--options로 정하세요)",
                        q.title
                    ),
                ));
            }
        }
    }
    for r in &a.results {
        if let Some(f) = &r.freq {
            if f.other_respondents > 0 && s.questions[r.q].kind != Kind::Text {
                v.push((
                    "low",
                    "surveyreport/other-answers",
                    format!("'{}': 보기에 없는 응답 {}명 (기타 응답)", s.questions[r.q].title, f.other_respondents),
                ));
            }
        }
    }
    for (name, why) in &a.excluded {
        v.push(("low", "surveyreport/personal-column", format!("'{name}' 열을 보고서에서 뺐어요 ({why})")));
    }
    if a.masked > 0 {
        v.push(("low", "surveyreport/masked", format!("응답에 적힌 개인정보 {}건을 보고서에서 가렸어요", a.masked)));
    }
    if let Some(g) = s.group() {
        let cross = surveystat::crosstab(&s.data.table, g, g);
        for (label, m) in cross.groups.iter().zip(&cross.members) {
            if m.len() < surveyreport::SMALL {
                v.push(("low", "surveyreport/small-group", format!("'{}' {label}: 응답 {}명 (응답 적음)", g.title, m.len())));
            }
        }
    }
    v
}

fn print_text(input: &str, s: &surveyreport::Survey, a: &surveyreport::Analysis, findings: &[(&str, &str, String)], out: &[String]) {
    let p = s.period();
    println!(
        "{input}: 응답자 {}명, 문항 {}개{}{}",
        s.respondents(),
        a.results.len(),
        s.encoding.map_or(String::new(), |e| format!(" ({e})")),
        if p.is_empty() { String::new() } else { format!(", 조사 기간 {p}") }
    );
    for (c, q) in s.questions.iter().enumerate() {
        let mark = if s.include[c] { " " } else { "-" };
        println!("{mark} {:>2}. {}  [{}] {}", c + 1, q.title, q.kind.label(), q.guess.reason);
    }
    println!();
    let mut n = 0;
    for it in &a.items {
        n += 1;
        let ids: Vec<usize> = match it {
            surveyreport::Item::Question(i) => vec![*i],
            surveyreport::Item::Grid(_, m) => m.clone(),
        };
        for i in ids {
            let r = &a.results[i];
            let q = &s.questions[r.q];
            println!("{n}. {} ({})", surveyreport::report::bare_title(&q.title), q.kind.label());
            if let Some(f) = &r.freq {
                for (l, &k) in q.choices.iter().zip(&f.counts) {
                    let pc = surveystat::pct(k, f.answered);
                    println!("     {l:<24} {k:>5}  {pc:>5}%  {}", report::bar(&pc));
                }
                if f.other_respondents > 0 {
                    println!("     {:<24} {:>5}", "기타 응답", f.other_respondents);
                }
            }
            if let Some(st) = &r.stats {
                println!("     {}", report::stats_line(q, st));
            }
            if q.kind == Kind::Text {
                println!("     {}", report::text_note(r));
            }
        }
    }
    if let Some((g, tables)) = &a.cross {
        println!();
        println!("교차 분석: {}별 (표 {}개)", s.questions[*g].title, tables.len());
    }
    for (sev, _, m) in findings {
        println!("{} {m}", if *sev == "low" { "·" } else { "!" });
    }
    for o in out {
        println!("저장: {o}");
    }
}
