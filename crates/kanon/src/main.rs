//! `kanon 자료.csv --qi ...`: who is singled out, and the least
//! generalizations that reach k-anonymity (and l-diversity).
//! Follows the repository's command-line rules (CLI.md).
use kanon::{Candidate, Column, Data, Hierarchy, Risk, Role, SearchOptions, SearchStats, Suppress};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::process::ExitCode;

#[rustfmt::skip] // a byte-for-byte copy of scripts/cli_std.rs (scripts/cli-sync.sh)
#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "kanon: k-익명성·l-다양성 지표와 최소 일반화 조합 (외부 의존 0)

사용법: kanon [선택] 자료.csv

  자료는 UTF-8 CSV(첫 줄 머리글, 행 = 사람). 파일이 없거나 -이면 표준입력.
  -로 시작하는 파일 이름은 -- 뒤에 준다.

  열 역할 (주지 않은 열은 그대로 둠):
  --qi 열:종류[,..]       준식별자. 종류: age 나이(그대로→5세→10세→20세→*),
                          date 날짜(일→월→분기→연→*), region 주소·지역
                          (시군구→시도→권역→*), postcode 우편번호(5→4→3자리→*),
                          occupation 직업분류 코드(세분류→대분류→*), keep 그대로/*,
                          maskN 뒤 N자 가림(예: mask3), custom (--map 표를 따름)
  --sensitive 열[,..]     민감 정보 (l-다양성을 잼)
  --id 열[,..]            직접 식별자 (결과에서 열을 지움)
  --age-top N             N세 이상을 한 구간으로 (예: 90)
  --age-start N           나이 구간을 N세부터 셈 (N세 미만은 한 구간)
  --map 열=표.csv         custom 열의 대응표: 줄마다 '값,1단계 값,2단계 값,...'

  목표:
  --k N                   무리 최소 인원 (기본 5)
  --l N                   무리 안 민감 정보 종류 수 (기본: 쓰지 않음)
  --suppress 비율         지울 수 있는 행 비율 (기본 0.01 = 1%)
  --max 열=단계[,..]      열마다 넘지 않을 단계 (0 = 그대로, 예: 나이=2 → 10세까지)
  --weight 열=무게[,..]   무게 반영 손실에 쓸 열 무게 (기본 1)

  결과:
  --top N                 후보 표에 보일 개수 (기본 20, JSON에는 전부)
  --apply 번호            후보 표의 번호(1부터)대로 바꾼다
  -o 파일                 바꾼 자료를 CSV로 저장 (UTF-8 BOM·CRLF, 엑셀용;
                          없으면 표준출력에 BOM 없이)
  --star                  작은 무리의 행을 지우지 않고 준식별자를 *로
  --json                  JSON 한 줄: input, ok, findings, rows, quasi, risk,
                          unknown, search(, applied) (CLI.md)
  -h, --help              이 도움말
  -V, --version           버전

  하지 않는 것: '적정'·'부적정' 판정, 다른 자료와 결합했을 때의 위험.

종료 코드: 0 작은 무리(k 또는 l 미만)에 든 사람이 없음(--apply면 결과 기준),
  1 있음(또는 자료를 읽을 수 없음), 2 사용 오류 또는 입출력 오류";

#[derive(Default)]
struct Args {
    file: Option<String>,
    qi: Vec<(String, String)>,
    sensitive: Vec<String>,
    id: Vec<String>,
    age_top: Option<u32>,
    age_start: Option<u32>,
    maps: Vec<(String, String)>,
    k: usize,
    l: Option<usize>,
    suppress: f64,
    max: Vec<(String, u8)>,
    weight: Vec<(String, f64)>,
    top: usize,
    apply: Option<usize>,
    out: Option<String>,
    star: bool,
    json: bool,
}

fn list(v: &str) -> Vec<String> {
    v.split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn pairs(v: &str, sep: char, what: &str) -> Vec<(String, String)> {
    list(v)
        .into_iter()
        .map(|p| match p.rsplit_once(sep) {
            Some((a, b)) if !a.trim().is_empty() => (a.trim().to_string(), b.trim().to_string()),
            _ => cli::usage_error(format_args!("{what}: '{p}'는 '열{sep}값' 모양이어야 해요")),
        })
        .collect()
}

fn num<T: std::str::FromStr>(v: &str, what: &str) -> T {
    v.trim()
        .parse()
        .unwrap_or_else(|_| cli::usage_error(format_args!("{what}: 숫자가 아니에요: '{v}'")))
}

fn parse(argv: &[String]) -> Args {
    let mut a = Args {
        k: 5,
        suppress: 0.01,
        top: 20,
        ..Args::default()
    };
    let mut it = argv.iter();
    let mut rest = false;
    while let Some(x) = it.next() {
        if rest || x == "-" || !x.starts_with('-') {
            if a.file.replace(x.clone()).is_some() {
                cli::usage_error("자료 파일은 하나만 받아요");
            }
            continue;
        }
        if x == "--" {
            rest = true;
            continue;
        }
        let (flag, inline) = match x.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f, Some(v.to_string())),
            _ => (x.as_str(), None),
        };
        let mut val = || -> String {
            inline
                .clone()
                .or_else(|| it.next().cloned())
                .unwrap_or_else(|| cli::usage_error(format_args!("{flag}: 값이 필요해요")))
        };
        match flag {
            "--qi" => a.qi.extend(pairs(&val(), ':', "--qi")),
            "--sensitive" => a.sensitive.extend(list(&val())),
            "--id" => a.id.extend(list(&val())),
            "--age-top" => a.age_top = Some(num(&val(), "--age-top")),
            "--age-start" => a.age_start = Some(num(&val(), "--age-start")),
            "--map" => a.maps.extend(pairs(&val(), '=', "--map")),
            "--k" => a.k = num(&val(), "--k"),
            "--l" => a.l = Some(num(&val(), "--l")),
            "--suppress" => {
                let s: f64 = num(&val(), "--suppress");
                if !(0.0..=1.0).contains(&s) {
                    cli::usage_error("--suppress: 0에서 1 사이 비율이어야 해요 (1% = 0.01)");
                }
                a.suppress = s;
            }
            "--max" => {
                for (c, v) in pairs(&val(), '=', "--max") {
                    a.max.push((c, num(&v, "--max")));
                }
            }
            "--weight" => {
                for (c, v) in pairs(&val(), '=', "--weight") {
                    let w: f64 = num(&v, "--weight");
                    if !(w.is_finite() && w >= 0.0) {
                        cli::usage_error("--weight: 0 이상의 수여야 해요");
                    }
                    a.weight.push((c, w));
                }
            }
            "--top" => a.top = num(&val(), "--top"),
            "--apply" => {
                let n: usize = num(&val(), "--apply");
                if n == 0 {
                    cli::usage_error("--apply: 번호는 1부터예요");
                }
                a.apply = Some(n);
            }
            "-o" | "--output" => a.out = Some(val()),
            "--star" => a.star = true,
            "--json" => a.json = true,
            _ => cli::usage_error(format_args!("unknown option '{x}'")),
        }
    }
    if a.k == 0 {
        cli::usage_error("--k: 1 이상이어야 해요");
    }
    if a.l == Some(0) {
        cli::usage_error("--l: 1 이상이어야 해요");
    }
    if a.qi.is_empty() {
        cli::usage_error("--qi로 준식별자 열을 하나 이상 정해 주세요");
    }
    a
}

fn hierarchy(kind: &str, col: &str, a: &Args) -> Hierarchy {
    if let Some(n) = kind.strip_prefix("mask") {
        let n: usize = if n.is_empty() { 3 } else { num(n, "--qi mask") };
        return Hierarchy::Mask(n.max(1));
    }
    match kind {
        "age" => match a.age_start {
            Some(start) => Hierarchy::AgeBands {
                start,
                top: a.age_top,
            },
            None => Hierarchy::Age { top: a.age_top },
        },
        "date" => Hierarchy::Date,
        "region" => Hierarchy::Region,
        "postcode" => Hierarchy::Postcode,
        "occupation" | "job" => Hierarchy::Occupation,
        "keep" => Hierarchy::Keep,
        "custom" => {
            let Some((_, path)) = a.maps.iter().find(|(c, _)| c == col) else {
                cli::usage_error(format_args!(
                    "--qi {col}:custom에는 --map {col}=표.csv가 필요해요"
                ))
            };
            let text = read_text(path).unwrap_or_else(|e| cli::fatal(e));
            let recs =
                kanon::csv::read(&text).unwrap_or_else(|e| cli::fatal(format_args!("{path}: {e}")));
            let depth = recs
                .iter()
                .map(|r| r.len())
                .max()
                .unwrap_or(1)
                .saturating_sub(1);
            let mut maps: Vec<Vec<(String, String)>> = vec![Vec::new(); depth];
            for r in &recs {
                for i in 0..r.len().saturating_sub(1) {
                    let p = (r[i].trim().to_string(), r[i + 1].trim().to_string());
                    if !p.0.is_empty() && !p.1.is_empty() && !maps[i].iter().any(|q| q.0 == p.0) {
                        maps[i].push(p);
                    }
                }
            }
            Hierarchy::Custom(maps)
        }
        _ => cli::usage_error(format_args!(
            "--qi: 모르는 종류 '{kind}' (age, date, region, postcode, occupation, keep, maskN, custom)"
        )),
    }
}

/// The file's bytes (an I/O failure exits 2).
fn read_bytes(path: &str) -> Vec<u8> {
    if path == "-" {
        let mut b = Vec::new();
        std::io::Read::read_to_end(&mut std::io::stdin(), &mut b)
            .unwrap_or_else(|e| cli::fatal(format_args!("-: {e}")));
        b
    } else {
        std::fs::read(path).unwrap_or_else(|e| cli::fatal(format_args!("{path}: {e}")))
    }
}

/// UTF-8 text, or why not.
fn utf8(bytes: Vec<u8>) -> Result<String, String> {
    String::from_utf8(bytes).map_err(|e| {
        format!(
            "UTF-8이 아니에요 ({}바이트째). 엑셀에서 'CSV UTF-8'로 저장해 주세요",
            e.utf8_error().valid_up_to() + 1
        )
    })
}

fn read_text(path: &str) -> Result<String, String> {
    utf8(read_bytes(path)).map_err(|e| format!("{path}: {e}"))
}

fn json_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{7f}' || c == '\u{2028}' || c == '\u{2029}' => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn json_f(x: f64) -> String {
    if x.is_finite() {
        format!("{}", (x * 1e6).round() / 1e6)
    } else {
        "null".into()
    }
}

struct Finding {
    rule: &'static str,
    severity: &'static str,
    message: String,
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.is_empty() && std::io::IsTerminal::is_terminal(&std::io::stdin()) {
        eprintln!("{USAGE}");
        return ExitCode::from(cli::EXIT_USAGE as u8);
    }
    let a = parse(&argv);
    let input = a.file.clone().unwrap_or_else(|| "-".into());
    let text = match utf8(read_bytes(&input)) {
        Ok(t) => t,
        Err(e) => return refuse(&input, &e),
    };
    let recs = match kanon::csv::read(&text) {
        Ok(r) => r,
        Err(e) => return refuse(&input, &e.to_string()),
    };
    if recs.is_empty() {
        return refuse(&input, "비어 있는 파일이에요");
    }
    let header: Vec<String> = recs[0].iter().map(|h| h.trim().to_string()).collect();
    let col_of = |name: &str| -> usize {
        header.iter().position(|h| h == name).unwrap_or_else(|| {
            cli::usage_error(format_args!(
                "'{name}' 열이 없어요 (머리글: {})",
                header.join(", ")
            ))
        })
    };
    let mut roles: Vec<Role> = vec![Role::Other; header.len()];
    let mut qi_kinds: Vec<(usize, String)> = Vec::new();
    for (name, kind) in &a.qi {
        let c = col_of(name);
        roles[c] = Role::Quasi(hierarchy(kind, name, &a));
        qi_kinds.push((c, kind.clone()));
    }
    for name in &a.sensitive {
        roles[col_of(name)] = Role::Sensitive;
    }
    for name in &a.id {
        roles[col_of(name)] = Role::Identifier;
    }
    let body = &recs[1..];
    let cols: Vec<Column> = header
        .iter()
        .enumerate()
        .map(|(i, h)| Column {
            name: h.clone(),
            role: roles[i].clone(),
            values: body
                .iter()
                .map(|r| r.get(i).cloned().unwrap_or_default())
                .collect(),
        })
        .collect();
    // quasi columns in column order (the node's order)
    let qcols: Vec<usize> = (0..cols.len())
        .filter(|&i| matches!(cols[i].role, Role::Quasi(_)))
        .collect();
    let qpos = |name: &str, what: &str| -> usize {
        let c = col_of(name);
        qcols.iter().position(|&q| q == c).unwrap_or_else(|| {
            cli::usage_error(format_args!("{what}: '{name}'은 준식별자가 아니에요"))
        })
    };
    let mut max_levels: Vec<Option<u8>> = vec![None; qcols.len()];
    for (name, lv) in &a.max {
        max_levels[qpos(name, "--max")] = Some(*lv);
    }
    let mut weights = vec![1.0; qcols.len()];
    for (name, w) in &a.weight {
        weights[qpos(name, "--weight")] = *w;
    }
    let hier = |q: usize| -> &Hierarchy {
        match &cols[qcols[q]].role {
            Role::Quasi(h) => h,
            _ => unreachable!(),
        }
    };
    let l = if a.sensitive.is_empty() { None } else { a.l };
    if a.l.is_some() && a.sensitive.is_empty() {
        cli::usage_error("--l에는 --sensitive 열이 필요해요");
    }

    let mut data = Data::new(&cols);
    let rows = data.rows();
    let bottom = vec![0u8; qcols.len()];
    let now = data.risk(&bottom, a.k, l).expect("bottom node");
    let unknown = data.unknown(&cols);
    let o = SearchOptions {
        k: a.k,
        l,
        suppress_limit: a.suppress,
        max_levels,
        weights,
    };
    let (cands, stats) = match data.search(&o) {
        Ok(r) => r,
        Err(e) => cli::usage_error(e),
    };

    let mut findings = Vec::new();
    if now.unique > 0 {
        findings.push(Finding {
            rule: "kanon/unique",
            severity: "high",
            message: format!("혼자인 사람 {}명 (원자료 그대로)", now.unique),
        });
    }
    if now.below_k_rows > 0 {
        findings.push(Finding {
            rule: "kanon/below-k",
            severity: "high",
            message: format!("{}명 미만 무리에 든 사람 {}명", a.k, now.below_k_rows),
        });
    }
    if let Some(l) = l {
        if now.below_l_classes > 0 {
            findings.push(Finding {
                rule: "kanon/below-l",
                severity: "medium",
                message: format!(
                    "민감 정보 종류가 {l}개 미만인 무리 {}개",
                    now.below_l_classes
                ),
            });
        }
    }
    for u in &unknown {
        findings.push(Finding {
            rule: "kanon/unread-values",
            severity: "low",
            message: format!(
                "'{}' 열에서 읽지 못한 값 {}개 (그대로 둠)",
                cols[u.column].name, u.count
            ),
        });
    }
    if cands.is_empty() {
        findings.push(Finding {
            rule: "kanon/no-candidate",
            severity: "medium",
            message: "지움 한도 안에서 통과하는 조합이 없어요 (한도나 열 제약을 늘려 보세요)"
                .into(),
        });
    }
    let mut ok = now.below_k_rows == 0 && (l.is_none() || now.below_l_classes == 0);

    // --apply
    let mut applied: Option<(usize, kanon::Table, bool)> = None;
    if let Some(n) = a.apply {
        let Some(c) = cands.get(n - 1) else {
            cli::usage_error(format_args!("--apply {n}: 후보는 {}개예요", cands.len()))
        };
        let mode = if a.star {
            Suppress::Star
        } else {
            Suppress::Delete
        };
        let t = data
            .apply(&cols, &c.node, a.k, l, mode)
            .expect("candidate node");
        let res_ok = result_ok(&t, &cols, a.k, l);
        ok = res_ok;
        if !res_ok {
            findings.push(Finding {
                rule: "kanon/applied-below-k",
                severity: "high",
                message: "결과에도 작은 무리가 남아요 (*로 바꾼 행이 k명 미만)".into(),
            });
        }
        let mut recs = vec![t.header.clone()];
        recs.extend(t.rows.iter().cloned());
        let csv = kanon::csv::write(&recs);
        match &a.out {
            // a file gets a UTF-8 byte order mark so that Excel reads it as UTF-8
            Some(p) if p != "-" => std::fs::write(p, ["\u{feff}", &csv].concat())
                .unwrap_or_else(|e| cli::fatal(format_args!("{p}: {e}"))),
            _ if a.json => cli::usage_error("--json과 --apply를 함께 쓰려면 -o 파일이 필요해요"),
            _ => print!("{csv}"),
        }
        applied = Some((n, t, res_ok));
    }

    if a.json {
        let mut s = String::new();
        s.push_str("{\"input\":");
        json_str(&mut s, &input);
        let _ = write!(s, ",\"ok\":{ok},\"findings\":[");
        for (i, f) in findings.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            let _ = write!(
                s,
                "{{\"rule\":\"{}\",\"severity\":\"{}\",\"message\":",
                f.rule, f.severity
            );
            json_str(&mut s, &f.message);
            s.push('}');
        }
        let _ = write!(s, "],\"rows\":{rows},\"quasi\":[");
        for (q, &c) in qcols.iter().enumerate() {
            if q > 0 {
                s.push(',');
            }
            s.push_str("{\"column\":");
            json_str(&mut s, &cols[c].name);
            s.push_str(",\"kind\":");
            json_str(
                &mut s,
                &qi_kinds
                    .iter()
                    .find(|k| k.0 == c)
                    .map_or(String::new(), |k| k.1.clone()),
            );
            s.push_str(",\"levels\":[");
            for v in 0..hier(q).levels() {
                if v > 0 {
                    s.push(',');
                }
                json_str(&mut s, &hier(q).level_name(v));
            }
            s.push_str("]}");
        }
        s.push_str("],\"sensitive\":[");
        for (i, n) in a.sensitive.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            json_str(&mut s, n);
        }
        s.push_str("],\"risk\":");
        risk_json(&mut s, &now);
        s.push_str(",\"unknown\":[");
        for (i, u) in unknown.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str("{\"column\":");
            json_str(&mut s, &cols[u.column].name);
            let _ = write!(s, ",\"count\":{},\"examples\":[", u.count);
            for (j, e) in u.examples.iter().enumerate() {
                if j > 0 {
                    s.push(',');
                }
                json_str(&mut s, e);
            }
            s.push_str("]}");
        }
        let _ = write!(
            s,
            "],\"search\":{{\"k\":{},\"l\":{},\"suppress\":{},\"suppress_rows\":{},\"nodes\":{},\"evaluated\":{},\"rolled\":{},\"candidates\":[",
            a.k,
            l.map_or("null".into(), |l| l.to_string()),
            json_f(a.suppress),
            stats.suppress_rows,
            stats.nodes,
            stats.evaluated,
            stats.rolled
        );
        for (i, c) in cands.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            let _ = write!(
                s,
                "{{\"rank\":{},\"node\":[{}],\"levels\":[",
                i + 1,
                c.node
                    .iter()
                    .map(|v| v.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            );
            for (q, &v) in c.node.iter().enumerate() {
                if q > 0 {
                    s.push(',');
                }
                json_str(&mut s, &hier(q).level_name(v as usize));
            }
            let _ = write!(
                s,
                "],\"suppressed\":{},\"classes\":{},\"avg_class\":{},\"below_l_classes\":{},\"loss\":{},\"weighted_loss\":{}}}",
                c.suppressed,
                c.classes,
                json_f(c.avg_class),
                c.below_l_classes,
                json_f(c.loss),
                json_f(c.weighted_loss)
            );
        }
        s.push_str("]}");
        if let Some((n, t, res_ok)) = &applied {
            let _ = write!(s, ",\"applied\":{{\"rank\":{n},\"output\":");
            json_str(&mut s, a.out.as_deref().unwrap_or("-"));
            let _ = write!(
                s,
                ",\"mode\":\"{}\",\"rows\":{},\"removed\":{},\"ok\":{res_ok}}}",
                if a.star { "star" } else { "delete" },
                t.rows.len(),
                t.removed.len()
            );
        }
        s.push('}');
        println!("{s}");
    } else {
        let text = report(
            &a,
            &cols,
            &qcols,
            rows,
            &now,
            &unknown,
            &cands,
            &stats,
            l,
            applied.as_ref().map(|x| (x.0, &x.1)),
        );
        if applied.is_some() && a.out.as_deref().is_none_or(|p| p == "-") {
            eprint!("{text}");
        } else {
            print!("{text}");
        }
    }
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(cli::EXIT_FAIL as u8)
    }
}

/// A file that cannot be read as CSV: exit 1 (with --json, one line).
fn refuse(input: &str, why: &str) -> ExitCode {
    let mut s = String::from("{\"input\":");
    json_str(&mut s, input);
    s.push_str(",\"ok\":false,\"error\":");
    json_str(&mut s, why);
    s.push_str(",\"findings\":[]}");
    if std::env::args().any(|a| a == "--json") {
        println!("{s}");
    } else {
        eprintln!("kanon: {input}: {why}");
    }
    ExitCode::from(cli::EXIT_FAIL as u8)
}

/// The written table judged on its own quasi values: no class below k (or l).
fn result_ok(t: &kanon::Table, cols: &[Column], k: usize, l: Option<usize>) -> bool {
    let kept: Vec<&Column> = cols.iter().filter(|c| c.role != Role::Identifier).collect();
    let qi: Vec<usize> = (0..kept.len())
        .filter(|&i| matches!(kept[i].role, Role::Quasi(_)))
        .collect();
    let se: Vec<usize> = (0..kept.len())
        .filter(|&i| kept[i].role == Role::Sensitive)
        .collect();
    let mut g: HashMap<Vec<&str>, (usize, Vec<std::collections::HashSet<&str>>)> = HashMap::new();
    for r in &t.rows {
        let e = g
            .entry(qi.iter().map(|&i| r[i].as_str()).collect())
            .or_insert_with(|| (0, vec![Default::default(); se.len()]));
        e.0 += 1;
        for (j, &i) in se.iter().enumerate() {
            e.1[j].insert(r[i].trim());
        }
    }
    g.values()
        .all(|(n, sets)| *n >= k && l.is_none_or(|l| sets.iter().all(|s| s.len() >= l)))
}

fn risk_json(s: &mut String, r: &Risk) {
    let _ = write!(
        s,
        "{{\"classes\":{},\"unique\":{},\"below_k_rows\":{},\"below_l_classes\":{},\"avg_class\":{},\"max_risk\":{}}}",
        r.classes,
        r.unique,
        r.below_k_rows,
        r.below_l_classes,
        json_f(r.avg_class),
        json_f(r.max_risk)
    );
}

fn pct(n: usize, d: usize) -> String {
    if d == 0 {
        "0".into()
    } else {
        format!("{:.1}", n as f64 * 100.0 / d as f64)
    }
}

fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn report(
    a: &Args,
    cols: &[Column],
    qcols: &[usize],
    rows: usize,
    now: &Risk,
    unknown: &[kanon::Unknown],
    cands: &[Candidate],
    stats: &SearchStats,
    l: Option<usize>,
    applied: Option<(usize, &kanon::Table)>,
) -> String {
    let mut s = String::new();
    let names: Vec<&str> = qcols.iter().map(|&c| cols[c].name.as_str()).collect();
    let _ = writeln!(
        s,
        "자료: {}명, 준식별자 {}개 ({})",
        thousands(rows),
        names.len(),
        names.join(", ")
    );
    if !a.sensitive.is_empty() {
        let _ = writeln!(s, "민감 정보: {}", a.sensitive.join(", "));
    }
    let _ = writeln!(s, "\n현재 위험 (원자료 그대로)");
    let _ = writeln!(
        s,
        "  무리 {}개, 평균 {:.1}명",
        thousands(now.classes),
        now.avg_class
    );
    let _ = writeln!(
        s,
        "  혼자인 사람 {}명 ({}%)",
        thousands(now.unique),
        pct(now.unique, rows)
    );
    let _ = writeln!(
        s,
        "  {}명 미만 무리에 든 사람 {}명 ({}%)",
        a.k,
        thousands(now.below_k_rows),
        pct(now.below_k_rows, rows)
    );
    if let Some(l) = l {
        let _ = writeln!(
            s,
            "  {}명 이상이지만 민감 정보 종류가 {l}개 미만인 무리 {}개",
            a.k,
            thousands(now.below_l_classes)
        );
    }
    for u in unknown {
        let _ = writeln!(
            s,
            "  '{}' 열에서 읽지 못한 값 {}개 (예: {}): 그대로 둠",
            cols[u.column].name,
            thousands(u.count),
            u.examples.join(", ")
        );
    }
    let _ = writeln!(
        s,
        "\n최소 통과 조합 (k={}{}, 지움 {}% 이하 = {}행): {}개, 조합 {}개 중 {}개만 셈",
        a.k,
        l.map_or(String::new(), |l| format!(", l={l}")),
        a.suppress * 100.0,
        thousands(stats.suppress_rows),
        cands.len(),
        thousands(stats.nodes),
        thousands(stats.evaluated)
    );
    if cands.is_empty() {
        let _ = writeln!(s, "  없음: 지움 한도나 열 제약을 늘려 보세요");
    } else {
        let _ = writeln!(
            s,
            "  번호  {}  | 지운 행 | 남은 무리 | 평균 무리 | 손실",
            names.join(" · ")
        );
        for (i, c) in cands.iter().take(a.top.max(1)).enumerate() {
            let lv: Vec<String> = c
                .node
                .iter()
                .enumerate()
                .map(|(q, &v)| match &cols[qcols[q]].role {
                    Role::Quasi(h) => h.level_name(v as usize),
                    _ => String::new(),
                })
                .collect();
            let _ = writeln!(
                s,
                "  {:>4}  {}  | {:>7} | {:>9} | {:>9.1} | {:.3}",
                i + 1,
                lv.join(" · "),
                thousands(c.suppressed),
                thousands(c.classes),
                c.avg_class,
                c.weighted_loss
            );
        }
        if cands.len() > a.top.max(1) {
            let _ = writeln!(s, "  … {}개 더 (--top, --json)", cands.len() - a.top.max(1));
        }
    }
    if let Some((n, t)) = applied {
        let _ = writeln!(
            s,
            "\n{n}번 조합으로 바꿈: {}행 남음, {}행 {}{}",
            thousands(t.rows.len()),
            thousands(t.removed.len()),
            if a.star { "*로 바꿈" } else { "지움" },
            a.out
                .as_deref()
                .filter(|p| *p != "-")
                .map_or(String::new(), |p| format!(" → {p}"))
        );
    }
    let _ = writeln!(
        s,
        "\n이 지표는 판단 자료예요. '적정' 판단과 다른 자료와의 결합 위험은 기관 절차가 정해요."
    );
    s
}
