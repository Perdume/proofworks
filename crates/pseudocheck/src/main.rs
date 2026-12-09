//! `pseudocheck 자료.xlsx`: who is singled out, and how far to generalize.
//! Follows the repository's command-line rules (CLI.md).
use pseudocheck::json::push_str;
use pseudocheck::kanon::Suppress;
use pseudocheck::{H, Plan, Prepared, RoleSpec, parse_ref_date, prepare, report, risk_report, search_report};
use std::fmt::Write as _;
use std::process::ExitCode;

// formatted as scripts/cli_std.rs, not with this crate's rustfmt.toml
#[rustfmt::skip]
#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "pseudocheck: 가명처리 적정성 검사 (재식별 위험 지표와 일반화 후보)

사용법: pseudocheck [선택] 자료.xlsx|자료.csv

  파일은 .xlsx, .csv, .tsv, .txt(한글 인코딩 무엇이든). 파일이 없으면 표준입력을
  읽는다(-도 표준입력). -로 시작하는 파일 이름은 -- 뒤에 준다.

  열 역할 (주지 않은 열은 머리글과 값 모양으로 알아서 정함):
  --qi 열:종류[,열:종류]   준식별자. 종류: age 나이, birth 생년월일(→나이),
                          date 날짜, region 주소·지역, postcode 우편번호,
                          occupation 직업 코드, keep 그대로/*, mask3 뒤 3자 가림
  --id 열[,열]            직접 식별자 (열을 지움)
  --sensitive 열[,열]     민감 정보 (l-다양성을 잼)
  --other 열[,열]         그대로 둠
  --ref-date YYYY-MM-DD   생년월일을 나이로 바꿀 기준일 (birth 열이 있으면 필요)
  --age-top N             N세 이상을 한 구간으로 (예: 90)

  목표:
  --k N                   무리 최소 인원 (기본 5)
  --l N                   무리 안 민감 정보 종류 수 (기본: 쓰지 않음)
  --suppress 비율         지울 수 있는 행 비율 (기본 0.01 = 1%)
  --max 열=단계[,..]      열마다 넘지 않을 단계 번호 (0 = 그대로, 예: 나이=2 → 10세까지)
  --weight 열=무게[,..]   손실에 매길 열 무게 (기본 1)

  결과:
  --apply 번호            후보 표의 번호(1부터)대로 바꾼다
  -o 파일                 바꾼 자료 저장 (.xlsx: 자료 + 처리 내역 시트, .csv: 자료만)
  --star                  작은 무리의 행을 지우지 않고 준식별자를 *로
  --report 파일           검토 보고서 저장 (.hwpx 또는 .docx)
  --sheet N, --header N   시트 번호, 머리글 행 번호 (1부터)
  --json                  JSON 한 줄: input, ok(위험한 사람 없음), findings, 그 뒤에
                          rows, columns, risk, unknown, candidates(, applied)
  -h, --help              이 도움말
  -V, --version           버전

  하지 않는 것: '적정' 판정, 다른 자료와 결합했을 때의 위험.

종료 코드: 0 작은 무리(k 또는 l 미만)에 든 사람이 없음(--apply면 결과 기준),
  1 있음, 2 사용 오류 또는 읽을 수 없는 파일";

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match real(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(cli::EXIT_FAIL as u8),
        Err(e) => cli::fatal(e),
    }
}

struct Args {
    file: Option<String>,
    qi: Vec<(String, H)>,
    id: Vec<String>,
    sensitive: Vec<String>,
    other: Vec<String>,
    max: Vec<(String, u8)>,
    weight: Vec<(String, f64)>,
    apply: Option<usize>,
    out: Option<String>,
    report: Option<String>,
    json: bool,
}

fn list(v: &str) -> Vec<String> {
    v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

fn pairs(v: &str, sep: char, what: &str) -> Vec<(String, String)> {
    list(v)
        .into_iter()
        .map(|p| match p.rsplit_once(sep) {
            Some((a, b)) => (a.trim().to_string(), b.trim().to_string()),
            None => cli::usage_error(format_args!("{what}: '{p}'는 '열{sep}값' 모양이어야 해요")),
        })
        .collect()
}

fn hier(s: &str) -> H {
    if let Some(n) = s.strip_prefix("mask") {
        let n: u8 = if n.is_empty() { 3 } else { n.parse().unwrap_or_else(|_| cli::usage_error(format_args!("--qi: 'mask{n}'"))) };
        return H::Mask(n.max(1));
    }
    H::from_id(s, 3).unwrap_or_else(|| {
        cli::usage_error(format_args!("--qi: 모르는 종류 '{s}' (age, birth, date, region, postcode, occupation, keep, maskN)"))
    })
}

fn parse(args: &[String], plan: &mut Plan) -> Args {
    let mut a = Args {
        file: None,
        qi: Vec::new(),
        id: Vec::new(),
        sensitive: Vec::new(),
        other: Vec::new(),
        max: Vec::new(),
        weight: Vec::new(),
        apply: None,
        out: None,
        report: None,
        json: false,
    };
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
        let num = |s: String, name: &str| -> usize {
            s.trim().parse().unwrap_or_else(|_| cli::usage_error(format_args!("{name}에는 수를 주세요")))
        };
        match x.as_str() {
            "--" => rest = true,
            "--json" => a.json = true,
            "--star" => plan.mode = Suppress::Star,
            "--qi" => a.qi.extend(pairs(&val("--qi"), ':', "--qi").into_iter().map(|(c, h)| (c, hier(&h)))),
            "--id" => a.id.extend(list(&val("--id"))),
            "--sensitive" => a.sensitive.extend(list(&val("--sensitive"))),
            "--other" => a.other.extend(list(&val("--other"))),
            "--max" => {
                for (c, v) in pairs(&val("--max"), '=', "--max") {
                    a.max.push((c, num(v, "--max").min(255) as u8));
                }
            }
            "--weight" => {
                for (c, v) in pairs(&val("--weight"), '=', "--weight") {
                    a.weight.push((c, v.parse().unwrap_or_else(|_| cli::usage_error("--weight에는 수를 주세요"))));
                }
            }
            "--ref-date" => {
                let v = val("--ref-date");
                plan.ref_date = Some(parse_ref_date(&v).unwrap_or_else(|| cli::usage_error("--ref-date는 YYYY-MM-DD 모양이어야 해요")));
            }
            "--age-top" => plan.age_top = Some(num(val("--age-top"), "--age-top") as u32),
            "--k" => plan.k = num(val("--k"), "--k").max(1),
            "--l" => plan.l = Some(num(val("--l"), "--l")).filter(|&l| l >= 2),
            "--suppress" => {
                let v = val("--suppress");
                plan.suppress = v
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|s| (0.0..=1.0).contains(s))
                    .unwrap_or_else(|| cli::usage_error("--suppress는 0에서 1 사이의 비율이에요 (예: 0.01)"));
            }
            "--apply" => a.apply = Some(num(val("--apply"), "--apply")),
            "-o" | "--output" => a.out = Some(val("-o")),
            "--report" => a.report = Some(val("--report")),
            "--sheet" => plan.sheet = Some(num(val("--sheet"), "--sheet").max(1) - 1),
            "--header" => plan.header = Some(num(val("--header"), "--header").max(1) - 1),
            _ => cli::usage_error(format_args!("unknown option '{x}'")),
        }
    }
    if (a.out.is_some() || a.report.is_some()) && a.apply.is_none() {
        cli::usage_error("-o와 --report는 --apply 번호와 같이 주세요");
    }
    if a.apply.is_some() && a.out.is_none() && a.report.is_none() {
        cli::usage_error("--apply에는 -o 또는 --report로 저장할 파일을 주세요");
    }
    a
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

fn column(names: &[String], want: &str, opt: &str) -> Result<usize, String> {
    names.iter().position(|n| n == want).ok_or_else(|| format!("{opt}: '{want}' 열이 없어요 (열: {})", names.join(", ")))
}

fn real(args: &[String]) -> Result<bool, String> {
    let mut plan = Plan::default();
    let a = parse(args, &mut plan);
    let (input, bytes) = read_input(&a.file)?;
    // first pass: the column names, to turn names into indices
    let first = prepare(&bytes, &Plan { ref_date: plan.ref_date.or(Some((2000, 1, 1))), ..plan.clone() })
        .map_err(|p| format!("{input}: {}", p.message))?;
    let names = first.data.names.clone();
    let mut roles: Vec<Option<RoleSpec>> = vec![None; names.len()];
    for (c, h) in &a.qi {
        roles[column(&names, c, "--qi")?] = Some(RoleSpec::Quasi(*h));
    }
    for c in &a.id {
        roles[column(&names, c, "--id")?] = Some(RoleSpec::Identifier);
    }
    for c in &a.sensitive {
        roles[column(&names, c, "--sensitive")?] = Some(RoleSpec::Sensitive);
    }
    for c in &a.other {
        roles[column(&names, c, "--other")?] = Some(RoleSpec::Other);
    }
    // with --qi, columns not named are not quasi-identifiers unless suggested as identifiers
    if !a.qi.is_empty() {
        for c in 0..names.len() {
            if roles[c].is_none() {
                roles[c] = Some(match first.roles[c] {
                    RoleSpec::Quasi(_) => RoleSpec::Other,
                    r => r,
                });
            }
        }
    }
    plan.roles = roles;
    plan.max = vec![None; names.len()];
    plan.weights = vec![1.0; names.len()];
    for (c, m) in &a.max {
        plan.max[column(&names, c, "--max")?] = Some(*m);
    }
    for (c, w) in &a.weight {
        plan.weights[column(&names, c, "--weight")?] = *w;
    }
    plan.sheet = Some(first.data.sheet);
    plan.header = Some(first.data.header);
    let needs_birth = (0..names.len()).any(|c| plan.roles[c].unwrap_or(first.roles[c]) == RoleSpec::Quasi(H::Birth));
    if needs_birth && plan.ref_date.is_none() {
        cli::usage_error("생년월일 열을 나이로 바꾸려면 --ref-date YYYY-MM-DD를 주세요 (또는 --qi 열:date)");
    }
    let mut p = prepare(&bytes, &plan).map_err(|e| format!("{input}: {}", e.message))?;
    let risk = risk_report(&p);
    let (search, cands, refused) = search_report(&p);
    let now = pseudocheck::kanon::risk(&p.cols, &p.bottom(), p.plan.k, p.l());
    let mut ok = now.below_k_rows == 0 && now.below_l_classes == 0;
    let mut applied = String::new();
    if let Some(n) = a.apply {
        let c = cands.get(n.wrapping_sub(1)).ok_or_else(|| format!("--apply {n}: 후보는 1~{}번이에요", cands.len()))?;
        p.plan.node = Some(c.node.clone());
        let s = report::summary(&p).map_err(|e| e.message)?;
        ok = s.after.below_k_rows == 0 && s.after.below_l_classes == 0;
        if let Some(out) = &a.out {
            let data =
                if out.to_lowercase().ends_with(".csv") { csv(&s.table) } else { report::processed_xlsx(&p).map_err(|e| e.message)?.0 };
            std::fs::write(out, data).map_err(|e| format!("{out}: {e}"))?;
        }
        if let Some(out) = &a.report {
            let docx = out.to_lowercase().ends_with(".docx");
            let data = report::review(&p, docx).map_err(|e| e.message)?;
            std::fs::write(out, data).map_err(|e| format!("{out}: {e}"))?;
        }
        let _ = write!(applied, "{{\"number\":{n},\"node\":{}", format!("{:?}", c.node).replace(' ', ""));
        let _ = write!(
            applied,
            ",\"removed\":{},\"rows\":{},\"classes\":{},\"min_class\":{}",
            s.table.removed.len(),
            s.after.rows,
            s.after.classes,
            s.after.min_class
        );
        applied.push_str(",\"text\":");
        push_str(&mut applied, &p.node_text(&c.node));
        applied.push('}');
    }
    if a.json {
        println!("{}", json_line(&input, ok, &p, &now, &risk, &search, &applied, cands.is_empty(), refused.as_deref()));
    } else {
        print_text(&input, &p, &now, &cands, &applied, refused.as_deref());
    }
    Ok(ok)
}

fn csv(t: &pseudocheck::kanon::Table) -> Vec<u8> {
    let field = |s: &str| if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() };
    let mut out = String::from("\u{feff}");
    for r in std::iter::once(&t.header).chain(&t.rows) {
        out.push_str(&r.iter().map(|c| field(c)).collect::<Vec<_>>().join(","));
        out.push_str("\r\n");
    }
    out.into_bytes()
}

#[allow(clippy::too_many_arguments)]
fn json_line(
    input: &str,
    ok: bool,
    p: &Prepared,
    now: &pseudocheck::kanon::Risk,
    risk: &str,
    search: &str,
    applied: &str,
    none: bool,
    refused: Option<&str>,
) -> String {
    let mut findings = Vec::new();
    let rows = p.data.rows;
    if now.unique > 0 {
        findings.push(cli::finding_json(
            "pseudocheck/unique",
            "high",
            &format!("혼자인 사람 {}명 ({:.1}%)", now.unique, now.unique as f64 * 100.0 / rows as f64),
        ));
    }
    if now.below_k_rows > 0 {
        findings.push(cli::finding_json(
            "pseudocheck/below-k",
            "high",
            &format!("{}명 미만 무리에 든 사람 {}명", p.plan.k, now.below_k_rows),
        ));
    }
    if now.below_l_classes > 0 {
        findings.push(cli::finding_json(
            "pseudocheck/below-l",
            "medium",
            &format!("민감 정보가 {}종 미만인 무리 {}개", p.l().unwrap_or(0), now.below_l_classes),
        ));
    }
    for u in pseudocheck::kanon::unknown(&p.cols) {
        let what = match p.roles[u.column] {
            RoleSpec::Quasi(h) => h.what(),
            _ => "값",
        };
        findings.push(cli::finding_with(
            "pseudocheck/unknown-values",
            "medium",
            &format!("{}: 알 수 없는 {what} {}개", p.data.names[u.column], u.count),
            &format!("\"column\":{}", cli::json_str(&p.data.names[u.column])),
        ));
    }
    if p.qi.is_empty() {
        findings.push(cli::finding_json("pseudocheck/no-quasi-identifiers", "medium", "준식별자 열이 없어요"));
    } else if let Some(m) = refused {
        findings.push(cli::finding_json("pseudocheck/too-many-combinations", "high", m));
    } else if none {
        findings.push(cli::finding_json(
            "pseudocheck/no-candidate",
            "high",
            "목표를 맞추는 일반화가 없어요 (지울 수 있는 행 비율을 늘리거나 열 제한을 풀어 보세요)",
        ));
    }
    // the report objects without their braces, after input/ok/findings
    let inner = |s: &str| s[1..s.len() - 1].to_string();
    let mut extra = format!("{{\"risk_report\":{{{}}},\"search\":{{{}}}", inner(risk), inner(search));
    if !applied.is_empty() {
        extra.push_str(",\"applied\":");
        extra.push_str(applied);
    }
    extra.push('}');
    cli::json_line(input, ok, &findings, &extra)
}

fn print_text(
    input: &str,
    p: &Prepared,
    now: &pseudocheck::kanon::Risk,
    cands: &[pseudocheck::kanon::Candidate],
    applied: &str,
    refused: Option<&str>,
) {
    let rows = p.data.rows;
    let pc = |n: usize| n as f64 * 100.0 / rows.max(1) as f64;
    println!("{input}: {}명 ({}행 머리글)", rows, p.data.header + 1);
    for c in 0..p.data.names.len() {
        println!("  {:<12} {}", p.data.names[c], p.roles[c].label());
    }
    for u in pseudocheck::kanon::unknown(&p.cols) {
        let what = match p.roles[u.column] {
            RoleSpec::Quasi(h) => h.what(),
            _ => "값",
        };
        println!("  ! {}: 알 수 없는 {what} {}개 (예: {})", p.data.names[u.column], u.count, u.examples.join(", "));
    }
    println!(
        "현재 위험: 무리 {}개, 혼자인 사람 {}명 ({:.1}%), {}명 미만 무리에 든 사람 {}명 ({:.1}%){}",
        now.classes,
        now.unique,
        pc(now.unique),
        p.plan.k,
        now.below_k_rows,
        pc(now.below_k_rows),
        p.l().map_or(String::new(), |l| format!(", 민감 정보 {l}종 미만 무리 {}개", now.below_l_classes))
    );
    if p.qi.is_empty() {
        println!("준식별자 열이 없어요.");
        return;
    }
    if let Some(m) = refused {
        println!("{m}");
        return;
    }
    println!(
        "최소 통과 조합 (k={}{}, 지움 ≤ {}행): {}개",
        p.plan.k,
        p.l().map_or(String::new(), |l| format!(", l={l}")),
        p.limit_rows(),
        cands.len()
    );
    let names: Vec<&str> = p.qi.iter().map(|&c| p.data.names[c].as_str()).collect();
    println!("  번호  {}  | 지우는 행  무리  평균 무리  l 미만 무리  손실", names.join("  "));
    for (i, c) in cands.iter().enumerate() {
        let lv: Vec<String> = p.qi.iter().zip(&c.node).map(|(&q, &v)| p.qi_level_name(q, v)).collect();
        println!(
            "  {:>4}  {}  | {:>8}  {:>4}  {:>9.1}  {:>11}  {:.3}",
            i + 1,
            lv.join("  "),
            c.suppressed,
            c.classes,
            c.avg_class,
            if p.l().is_some() { c.below_l_classes.to_string() } else { "-".into() },
            c.weighted_loss
        );
    }
    if !applied.is_empty() {
        println!("적용: {applied}");
    }
}
