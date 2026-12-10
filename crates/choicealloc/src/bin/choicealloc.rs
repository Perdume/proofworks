//! `choicealloc`: the best assignment from ranked choices (or scores) and capacities, with a
//! certificate anyone can check.

use std::collections::HashMap;
use std::io::Write;
use std::process::exit;

use choicealloc::cert::{Certificate, Settings};
use choicealloc::pairs::{self, Scores};
use choicealloc::prefs::{self, Instance, Policy};
use choicealloc::{check, flow};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
choicealloc: 희망 배정 — 지망과 정원으로 가장 좋은 배정을 만들고, 최선임을 보이는 증명서를 함께 낸다

사용법:
  choicealloc solve 희망.csv --cap 정원.csv [선택...]
      가장 좋은 배정을 결과 CSV(이름,배정,지망)로 표준출력(또는 -o 파일)에 쓴다.
      지망별 수와 미배정 수는 표준오류에 쓴다.
  choicealloc verify 희망.csv --cap 정원.csv 결과.csv 증명서.json [--cols 열,...]
      결과가 증명서에 적힌 설정에서 최선인지 배정기 없이 확인한다
      (점수표 증명서면 첫 파일은 점수표).
  choicealloc compare 희망.csv --cap 정원.csv [선택...]
      네 방식의 지망별 수를 나란히: 미배정 최소, 1지망 최대(두 최적 정책),
      1지망 추첨 후 남은 자리(보스턴 방식), 추첨 순서대로 고르기.
  choicealloc pairs 점수.csv --cap 정원.csv --per R [--max-score 3] [--even] [--cert 파일] [-o 파일]
      사람마다 R자리(위원 배정). 점수표의 첫 열은 이름, 나머지 열은 자리,
      칸은 0~최고 점수, 빈칸이나 x는 제척. 우선순위: 못 채운 자리 최소 →
      점수 0 배정 최소 → 점수 합 최대 (--even이면 다음으로 부담을 고르게).

선택 (solve, compare):
  --policy min-unassigned|rank-maximal
                        미배정 최소(기본: 못 들어가는 사람을 최소로, 다음 1지망 최대, ...)
                        또는 1지망 최대(1지망을 최대로, 다음 1·2지망, ..., 마지막 배정 수)
  --seed-order 순서.txt  추첨 순서: 한 줄에 이름 하나, 위가 먼저(같은 이름은 나온 차례대로).
                        없으면 희망 파일의 줄 순서. 같은 값 사이의 동점을 이 순서로 깬다
  --strict-lottery      정책값은 그대로 두고 추첨 순서대로 한 사람씩 가장 좋은 지망을 고정
  --cols 이름,1지망,...  열 이름(첫째가 이름 열, 나머지가 지망 순서). 기본은 '이름'과 'N지망' 열
  --fixed 고정.csv       이름,자리 줄: 먼저 넣고 정원에서 뺀다
  --forbid 금지.csv      이름,자리 줄: 그 사람의 그 지망을 지운다
  --priority 열=값,값    그 열 값이 앞에 적힌 사람부터 먼저 최적화(예: 학년=3,2)
  --cert 증명서.json     증명서를 쓴다
  -o 결과.csv            결과를 표준출력 대신 파일에

파일은 UTF-8 CSV(BOM 허용, 따옴표 규칙 RFC 4180). 정원 파일은 '자리,정원' 두 열이고
머리글 줄은 있어도 없어도 된다. 희망 파일의 자리 이름은 정원 파일과 정확히 같아야 한다
(다르면 줄 번호와 함께 알린다). '-'는 표준입력.

종료 코드:
  0  성공 (verify: 최선임이 확인됨)
  1  입력 내용이 잘못됨, 또는 verify가 결과를 거절함
  2  사용 오류, 파일을 읽거나 쓸 수 없음
";

/// A data error: message on stderr, exit 1.
fn reject(msg: impl std::fmt::Display) -> ! {
    eprintln!("{}: {msg}", cli::NAME);
    exit(cli::EXIT_FAIL)
}

fn read_text(path: &str) -> String {
    let bytes = if path == "-" {
        cli::read_stdin(USAGE)
    } else {
        std::fs::read(path).unwrap_or_else(|e| cli::fatal(format_args!("{path}: {e}")))
    };
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes).to_vec();
    String::from_utf8(bytes)
        .unwrap_or_else(|_| reject(format_args!("{path}: UTF-8이 아니에요 (엑셀 CSV는 'CSV UTF-8'로 저장)")))
}

/// RFC 4180 records with the line number each starts on. Blank lines are skipped.
fn csv(path: &str) -> Vec<(usize, Vec<String>)> {
    let text = read_text(path);
    let mut out = Vec::new();
    let mut rec: Vec<String> = Vec::new();
    let mut field = String::new();
    let (mut line, mut start) = (1usize, 1usize);
    let mut quoted = false;
    let mut at_start = true;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => quoted = false,
                '\n' => {
                    line += 1;
                    field.push(c);
                }
                _ => field.push(c),
            }
            continue;
        }
        match c {
            '"' if field.is_empty() => {
                quoted = true;
                at_start = false;
            }
            ',' => {
                rec.push(std::mem::take(&mut field));
                at_start = false;
            }
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' | '\r' => {
                rec.push(std::mem::take(&mut field));
                if !(at_start && rec.len() == 1 && rec[0].is_empty()) {
                    out.push((start, std::mem::take(&mut rec)));
                }
                rec.clear();
                line += 1;
                start = line;
                at_start = true;
            }
            _ => {
                field.push(c);
                at_start = false;
            }
        }
    }
    if quoted {
        reject(format_args!("{path}: {start}줄에서 시작한 따옴표가 닫히지 않았어요"));
    }
    if !at_start || !field.is_empty() {
        rec.push(field);
        out.push((start, rec));
    }
    for (_, r) in &mut out {
        for f in r.iter_mut() {
            *f = f.trim().to_string();
        }
    }
    out.retain(|(_, r)| r.iter().any(|f| !f.is_empty()));
    out
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() }
}

/// The capacity table: place names and capacities.
fn caps(path: &str) -> (Vec<String>, Vec<u32>, HashMap<String, u32>) {
    let rows = csv(path);
    let (mut names, mut cap, mut index) = (Vec::new(), Vec::new(), HashMap::new());
    for (k, (line, r)) in rows.iter().enumerate() {
        let num = r.get(1).map(|x| x.parse::<u32>());
        if k == 0 && !matches!(num, Some(Ok(_))) {
            continue; // header
        }
        let name = r[0].clone();
        let c = match num {
            Some(Ok(c)) => c,
            _ => reject(format_args!("{path} {line}줄: 정원은 0 이상의 정수여야 해요")),
        };
        if name.is_empty() {
            reject(format_args!("{path} {line}줄: 자리 이름이 비었어요"));
        }
        if index.insert(name.clone(), names.len() as u32).is_some() {
            reject(format_args!("{path} {line}줄: '{name}'이(가) 두 번 나와요"));
        }
        names.push(name);
        cap.push(c);
    }
    if names.is_empty() {
        reject(format_args!("{path}: 자리가 하나도 없어요"));
    }
    (names, cap, index)
}

struct Opts {
    cap: Option<String>,
    policy: Policy,
    seed_order: Option<String>,
    strict: bool,
    cols: Option<Vec<String>>,
    fixed: Option<String>,
    forbid: Option<String>,
    priority: Option<(String, Vec<String>)>,
    cert: Option<String>,
    out: Option<String>,
    per: Option<u32>,
    max_score: u32,
    even: bool,
    files: Vec<String>,
}

fn parse_opts(args: Vec<String>) -> Opts {
    let mut o = Opts {
        cap: None,
        policy: Policy::MinUnassigned,
        seed_order: None,
        strict: false,
        cols: None,
        fixed: None,
        forbid: None,
        priority: None,
        cert: None,
        out: None,
        per: None,
        max_score: 3,
        even: false,
        files: Vec::new(),
    };
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        let mut val = |name: &str| it.next().unwrap_or_else(|| cli::usage_error(format_args!("{name} needs a value")));
        match a.as_str() {
            "--" => {
                o.files.extend(it.by_ref());
            }
            "--cap" => o.cap = Some(val("--cap")),
            "--policy" => {
                let v = val("--policy");
                o.policy = Policy::parse(&v).unwrap_or_else(|| {
                    cli::usage_error(format_args!("--policy: '{v}' (min-unassigned or rank-maximal)"))
                });
            }
            "--seed-order" => o.seed_order = Some(val("--seed-order")),
            "--strict-lottery" => o.strict = true,
            "--cols" => o.cols = Some(val("--cols").split(',').map(|s| s.trim().to_string()).collect()),
            "--fixed" => o.fixed = Some(val("--fixed")),
            "--forbid" => o.forbid = Some(val("--forbid")),
            "--priority" => {
                let v = val("--priority");
                let Some((col, vals)) = v.split_once('=') else {
                    cli::usage_error("--priority takes 열=값,값 (e.g. 학년=3,2)")
                };
                o.priority = Some((col.trim().to_string(), vals.split(',').map(|s| s.trim().to_string()).collect()));
            }
            "--cert" => o.cert = Some(val("--cert")),
            "-o" | "--output" => o.out = Some(val("-o")),
            "--per" => {
                let v = val("--per");
                o.per =
                    Some(v.parse().unwrap_or_else(|_| cli::usage_error(format_args!("--per: '{v}' is not a count"))));
            }
            "--max-score" => {
                let v = val("--max-score");
                o.max_score =
                    v.parse().unwrap_or_else(|_| cli::usage_error(format_args!("--max-score: '{v}' is not a count")));
            }
            "--even" => o.even = true,
            _ => {
                cli::reject_option(&a);
                if a.len() > 1 && a.starts_with('-') && a != "-" {
                    cli::usage_error(format_args!("unknown option '{a}'"));
                }
                o.files.push(a);
            }
        }
    }
    o
}

/// The choices table: names, choices as place indices, and the value of the priority
/// column per person.
struct Choices {
    names: Vec<String>,
    lines: Vec<usize>,
    prefs: Vec<Vec<u32>>,
    tier_vals: Vec<String>,
}

fn choices(path: &str, o: &Opts, index: &HashMap<String, u32>) -> Choices {
    let rows = csv(path);
    let Some((_, head)) = rows.first() else { reject(format_args!("{path}: 비어 있어요")) };
    let col = |name: &str| head.iter().position(|h| h == name);
    let (name_col, pref_cols): (usize, Vec<usize>) = match &o.cols {
        Some(c) if !c.is_empty() => {
            let ix: Vec<usize> =
                c.iter().map(|n| col(n).unwrap_or_else(|| reject(format_args!("{path}: '{n}' 열이 없어요")))).collect();
            (ix[0], ix[1..].to_vec())
        }
        _ => {
            let nc = col("이름")
                .unwrap_or_else(|| reject(format_args!("{path}: '이름' 열이 없어요 (--cols로 열 이름을 정하세요)")));
            let mut pc: Vec<(u32, usize)> = head
                .iter()
                .enumerate()
                .filter_map(|(k, h)| h.strip_suffix("지망").and_then(|d| d.parse::<u32>().ok()).map(|d| (d, k)))
                .collect();
            pc.sort();
            if pc.is_empty() {
                reject(format_args!("{path}: '1지망' 같은 지망 열이 없어요 (--cols로 열 이름을 정하세요)"));
            }
            (nc, pc.into_iter().map(|x| x.1).collect())
        }
    };
    let tier_col = o
        .priority
        .as_ref()
        .map(|(c, _)| col(c).unwrap_or_else(|| reject(format_args!("{path}: --priority의 '{c}' 열이 없어요"))));
    let mut ch = Choices { names: Vec::new(), lines: Vec::new(), prefs: Vec::new(), tier_vals: Vec::new() };
    for (line, r) in &rows[1..] {
        let cell = |k: usize| r.get(k).map(String::as_str).unwrap_or("");
        let name = cell(name_col);
        if name.is_empty() {
            reject(format_args!("{path} {line}줄: 이름이 비었어요"));
        }
        let mut p = Vec::new();
        for &k in &pref_cols {
            let v = cell(k);
            if v.is_empty() {
                continue;
            }
            let j = *index
                .get(v)
                .unwrap_or_else(|| reject(format_args!("{path} {line}줄: '{v}'은(는) 정원 파일에 없는 자리예요")));
            if p.contains(&j) {
                reject(format_args!("{path} {line}줄: '{v}'을(를) 두 번 골랐어요"));
            }
            p.push(j);
        }
        ch.names.push(name.to_string());
        ch.lines.push(*line);
        ch.prefs.push(p);
        ch.tier_vals.push(tier_col.map(|k| cell(k).to_string()).unwrap_or_default());
    }
    ch
}

/// Person index of each name; `None` when the name is not unique.
fn by_name(names: &[String]) -> HashMap<&str, Option<u32>> {
    let mut m: HashMap<&str, Option<u32>> = HashMap::new();
    for (i, n) in names.iter().enumerate() {
        m.entry(n.as_str()).and_modify(|e| *e = None).or_insert(Some(i as u32));
    }
    m
}

fn pair_file(path: &str, names: &[String], index: &HashMap<String, u32>) -> Vec<(u32, u32)> {
    let who = by_name(names);
    let mut out = Vec::new();
    for (k, (line, r)) in csv(path).iter().enumerate() {
        let (n, p) = (r[0].as_str(), r.get(1).map(String::as_str).unwrap_or(""));
        if k == 0 && !who.contains_key(n) && !index.contains_key(p) {
            continue; // header
        }
        let i = match who.get(n) {
            Some(Some(i)) => *i,
            Some(None) => reject(format_args!("{path} {line}줄: 이름 '{n}'인 사람이 여럿이에요")),
            None => reject(format_args!("{path} {line}줄: '{n}'은(는) 희망 파일에 없는 이름이에요")),
        };
        let j = *index
            .get(p)
            .unwrap_or_else(|| reject(format_args!("{path} {line}줄: '{p}'은(는) 정원 파일에 없는 자리예요")));
        if !out.contains(&(i, j)) {
            out.push((i, j));
        }
    }
    out
}

fn seed_order(path: &str, names: &[String]) -> Vec<u32> {
    let mut queue: HashMap<&str, std::collections::VecDeque<u32>> = HashMap::new();
    for (i, n) in names.iter().enumerate() {
        queue.entry(n.as_str()).or_default().push_back(i as u32);
    }
    let mut lottery = vec![u32::MAX; names.len()];
    let mut k = 0u32;
    for (no, l) in read_text(path).lines().enumerate() {
        let n = l.trim();
        if n.is_empty() {
            continue;
        }
        let i = queue.get_mut(n).and_then(|q| q.pop_front()).unwrap_or_else(|| {
            reject(format_args!("{path} {}줄: '{n}'은(는) 희망 파일에 없거나 너무 많이 나와요", no + 1))
        });
        lottery[i as usize] = k;
        k += 1;
    }
    if let Some(i) = lottery.iter().position(|&x| x == u32::MAX) {
        reject(format_args!("{path}: '{}'이(가) 추첨 순서에 없어요", names[i]));
    }
    lottery
}

fn instance(o: &Opts, ch: &Choices, cap: Vec<u32>, index: &HashMap<String, u32>) -> Instance {
    let mut inst =
        Instance { cap, prefs: ch.prefs.clone(), policy: o.policy, strict_lottery: o.strict, ..Instance::default() };
    if let Some(p) = &o.fixed {
        inst.fixed = pair_file(p, &ch.names, index);
    }
    if let Some(p) = &o.forbid {
        inst.forbid = pair_file(p, &ch.names, index);
        inst.forbid.retain(|f| !inst.fixed.contains(f));
    }
    if let Some((_, vals)) = &o.priority {
        inst.tier =
            ch.tier_vals.iter().map(|v| vals.iter().position(|x| x == v).unwrap_or(vals.len()) as u32).collect();
    }
    if let Some(p) = &o.seed_order {
        inst.lottery = seed_order(p, &ch.names);
    }
    inst
}

fn write_out(o: &Opts, text: &str) {
    match &o.out {
        Some(p) if p != "-" => std::fs::write(p, text).unwrap_or_else(|e| cli::fatal(format_args!("{p}: {e}"))),
        _ => {
            let mut s = std::io::stdout().lock();
            if s.write_all(text.as_bytes()).and_then(|_| s.flush()).is_err() {
                exit(cli::EXIT_USAGE);
            }
        }
    }
}

fn write_cert(o: &Opts, c: &Certificate) {
    if let Some(p) = &o.cert {
        std::fs::write(p, c.to_json() + "\n").unwrap_or_else(|e| cli::fatal(format_args!("{p}: {e}")));
    }
}

fn counts_line(s: &prefs::Summary) -> String {
    let mut parts: Vec<String> = s.by_rank.iter().enumerate().map(|(r, c)| format!("{}지망 {c}", r + 1)).collect();
    parts.push(format!("미배정 {}", s.unassigned));
    if s.fixed > 0 {
        parts.push(format!("고정 {}", s.fixed));
    }
    parts.join(", ")
}

fn need_tables(o: &Opts, what: &str) -> (String, String) {
    let Some(cap) = o.cap.clone() else { cli::usage_error(format_args!("{what} needs --cap 정원.csv")) };
    let Some(input) = o.files.first().cloned() else { cli::usage_error(format_args!("{what} needs an input table")) };
    (input, cap)
}

fn cmd_solve(o: Opts) {
    let (input, cap_path) = need_tables(&o, "solve");
    if o.files.len() > 1 {
        cli::usage_error(format_args!("unexpected argument '{}'", o.files[1]));
    }
    let (places, cap, index) = caps(&cap_path);
    let ch = choices(&input, &o, &index);
    let inst = instance(&o, &ch, cap, &index);
    let out = prefs::solve(&inst).unwrap_or_else(|e| reject(e));
    let mut text = String::from("이름,배정,지망\n");
    for (i, a) in out.assign.iter().enumerate() {
        let (place, rank) = match a.first() {
            None => (String::new(), String::new()),
            Some(&j) if inst.fixed.contains(&(i as u32, j)) => (places[j as usize].clone(), "고정".to_string()),
            Some(&j) => {
                let r = inst.prefs[i].iter().position(|&x| x == j).map_or(String::new(), |r| (r + 1).to_string());
                (places[j as usize].clone(), r)
            }
        };
        text.push_str(&format!("{},{},{}\n", csv_field(&ch.names[i]), csv_field(&place), rank));
    }
    write_out(&o, &text);
    write_cert(&o, &Certificate::choices(&inst, out.cost, &out.potentials));
    eprintln!(
        "{}: {} ({}명, {}곳, 정책 {})",
        cli::NAME,
        counts_line(&out.summary),
        ch.names.len(),
        places.len(),
        o.policy.name()
    );
    for u in &out.unfilled {
        eprintln!(
            "{}: 미배정 {}: 지망 중 정원이 찬 곳 {}, 금지된 곳 {}",
            cli::NAME,
            ch.names[u.person as usize],
            u.full,
            u.forbidden
        );
    }
}

fn cmd_compare(o: Opts) {
    let (input, cap_path) = need_tables(&o, "compare");
    let (_, cap, index) = caps(&cap_path);
    let ch = choices(&input, &o, &index);
    let mut inst = instance(&o, &ch, cap, &index);
    let k = inst.prefs.iter().map(Vec::len).max().unwrap_or(0);
    let mut rows: Vec<(String, prefs::Summary)> = Vec::new();
    for (label, p) in [("미배정 최소 (최적)", Policy::MinUnassigned), ("1지망 최대 (최적)", Policy::RankMaximal)]
    {
        inst.policy = p;
        let out = prefs::solve(&inst).unwrap_or_else(|e| reject(e));
        rows.push((label.to_string(), out.summary));
    }
    rows.push(("1지망 추첨 후 남은 자리".to_string(), prefs::summarize(&inst, &prefs::boston(&inst))));
    rows.push(("추첨 순서대로 고르기".to_string(), prefs::summarize(&inst, &prefs::serial_dictatorship(&inst))));
    let mut text = String::from("방식");
    for r in 0..k {
        text.push_str(&format!(",{}지망", r + 1));
    }
    text.push_str(",미배정\n");
    for (label, s) in rows {
        text.push_str(&label);
        for c in &s.by_rank {
            text.push_str(&format!(",{c}"));
        }
        text.push_str(&format!(",{}\n", s.unassigned));
    }
    write_out(&o, &text);
}

fn scores(path: &str, index: &HashMap<String, u32>, m: usize) -> (Vec<String>, Vec<Vec<Option<u32>>>) {
    let rows = csv(path);
    let Some((_, head)) = rows.first() else { reject(format_args!("{path}: 비어 있어요")) };
    let mut col_place = Vec::new();
    for h in &head[1..] {
        let j = *index
            .get(h.as_str())
            .unwrap_or_else(|| reject(format_args!("{path} 1줄: '{h}'은(는) 정원 파일에 없는 자리예요")));
        col_place.push(j as usize);
    }
    let mut names = Vec::new();
    let mut score = Vec::new();
    for (line, r) in &rows[1..] {
        let name = r[0].clone();
        if name.is_empty() {
            reject(format_args!("{path} {line}줄: 이름이 비었어요"));
        }
        let mut row = vec![None; m];
        for (k, &j) in col_place.iter().enumerate() {
            let v = r.get(k + 1).map(String::as_str).unwrap_or("");
            row[j] = match v {
                "" | "x" | "X" | "제척" => None,
                _ => Some(v.parse().unwrap_or_else(|_| {
                    reject(format_args!("{path} {line}줄: 점수 '{v}'은(는) 0 이상의 정수가 아니에요"))
                })),
            };
        }
        names.push(name);
        score.push(row);
    }
    (names, score)
}

fn cmd_pairs(o: Opts) {
    let (input, cap_path) = need_tables(&o, "pairs");
    let per = o.per.unwrap_or_else(|| cli::usage_error("pairs needs --per R"));
    let (places, cap, index) = caps(&cap_path);
    let (names, score) = scores(&input, &index, places.len());
    let s = Scores { score, cap, per, max_score: o.max_score, even: o.even };
    let (net, sol, rep) = pairs::solve(&s).unwrap_or_else(|e| reject(e));
    let mut text = String::from("이름");
    for k in 0..per {
        text.push_str(&format!(",자리{}", k + 1));
    }
    text.push('\n');
    for (i, a) in sol.assign.iter().enumerate() {
        text.push_str(&csv_field(&names[i]));
        for k in 0..per as usize {
            text.push(',');
            if let Some(&j) = a.get(k) {
                text.push_str(&csv_field(&places[j as usize]));
            }
        }
        text.push('\n');
    }
    write_out(&o, &text);
    write_cert(&o, &Certificate::scores(&s, sol.cost, &sol.potentials));
    let (lo, hi) = (rep.load.iter().min().copied().unwrap_or(0), rep.load.iter().max().copied().unwrap_or(0));
    eprintln!(
        "{}: 못 채운 자리 {}, 점수 0 배정 {}, 점수 합 {}, 최고 점수 배정 {}, 부담 {lo}~{hi}",
        cli::NAME,
        rep.unfilled,
        rep.zero,
        rep.total,
        rep.top
    );
    for u in flow::unfilled(&net, &sol) {
        eprintln!(
            "{}: {}: {}자리 못 채움 (제척 {}곳, 정원 찬 곳 {}곳)",
            cli::NAME,
            names[u.person as usize],
            u.missing,
            u.forbidden,
            u.full
        );
    }
}

fn cmd_verify(o: Opts) {
    let (input, cap_path) = need_tables(&o, "verify");
    let [_, result, cert_path] = o.files.as_slice() else {
        cli::usage_error("verify needs 희망.csv 결과.csv 증명서.json (and --cap 정원.csv)")
    };
    let cert = Certificate::from_json(&read_text(cert_path)).unwrap_or_else(|e| reject(e));
    let (places, cap, index) = caps(&cap_path);
    let rows = csv(result);
    let Some((_, head)) = rows.first() else { reject(format_args!("{result}: 비어 있어요")) };
    let name_col =
        head.iter().position(|h| h == "이름").unwrap_or_else(|| reject(format_args!("{result}: '이름' 열이 없어요")));
    let refuse = |why: String| -> ! {
        eprintln!("{}: 거절: {why}", cli::NAME);
        exit(cli::EXIT_FAIL)
    };
    let read_assign = |names: &[String], cols: &[usize]| -> Vec<Vec<u32>> {
        if rows.len() - 1 != names.len() {
            refuse(format!("결과는 {}명, 입력은 {}명이에요", rows.len() - 1, names.len()));
        }
        let mut assign = Vec::new();
        for (i, (line, r)) in rows[1..].iter().enumerate() {
            let cell = |k: usize| r.get(k).map(String::as_str).unwrap_or("");
            if cell(name_col) != names[i] {
                refuse(format!(
                    "{result} {line}줄: 이름 '{}', 입력의 {}번째 사람은 '{}'",
                    cell(name_col),
                    i + 1,
                    names[i]
                ));
            }
            let mut a = Vec::new();
            for &k in cols {
                let v = cell(k);
                if !v.is_empty() {
                    a.push(*index.get(v).unwrap_or_else(|| {
                        refuse(format!("{result} {line}줄: '{v}'은(는) 정원 파일에 없는 자리예요"))
                    }));
                }
            }
            assign.push(a);
        }
        assign
    };
    match &cert.settings {
        Settings::Choices { .. } => {
            let ch = choices(&input, &o, &index);
            let col = head
                .iter()
                .position(|h| h == "배정")
                .unwrap_or_else(|| reject(format_args!("{result}: '배정' 열이 없어요")));
            let assign = read_assign(&ch.names, &[col]);
            let inst = cert.choice_instance(cap, ch.prefs.clone()).unwrap_or_else(|e| refuse(e));
            match prefs::verify(&inst, &assign, &cert.potentials, Some(cert.cost)) {
                Ok(()) => {
                    let s = prefs::summarize(&inst, &assign);
                    println!(
                        "최선임이 확인됐어요: {} (정책 {}{})",
                        counts_line(&s),
                        inst.policy.name(),
                        if inst.strict_lottery { ", 엄격한 추첨 순서" } else { "" }
                    );
                }
                Err(w) => refuse(format!("최선이 아니거나 바뀐 결과예요 ({w})")),
            }
        }
        Settings::Scores { .. } => {
            let (names, score) = scores(&input, &index, places.len());
            let cols: Vec<usize> = (0..head.len()).filter(|&k| k != name_col).collect();
            let assign = read_assign(&names, &cols);
            let s = cert.score_instance(cap, score).unwrap_or_else(|e| refuse(e));
            let net = pairs::network(&s).unwrap_or_else(|e| refuse(e));
            let missing: Vec<u32> = assign.iter().map(|a| s.per.saturating_sub(a.len() as u32)).collect();
            if let Some(i) = assign.iter().position(|a| a.len() > s.per as usize) {
                refuse(format!("{}: 자리가 {}개, 필요한 수는 {}", names[i], assign[i].len(), s.per));
            }
            match check::verify(&net, &assign, &missing, &cert.potentials) {
                Ok(()) if flow::cost_of(&net, &assign, &missing) == cert.cost => {
                    let r = pairs::report(&s, &assign);
                    println!(
                        "최선임이 확인됐어요: 못 채운 자리 {}, 점수 0 배정 {}, 점수 합 {}",
                        r.unfilled, r.zero, r.total
                    );
                }
                Ok(()) => refuse("증명서의 비용과 결과의 비용이 달라요".to_string()),
                Err(w) => refuse(format!("최선이 아니거나 바뀐 결과예요 ({w})")),
            }
        }
    }
}

fn main() {
    cli::std_flags(USAGE);
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing command (solve, verify, compare, pairs)");
    }
    let cmd = args.remove(0);
    let o = parse_opts(args);
    match cmd.as_str() {
        "solve" => cmd_solve(o),
        "verify" => cmd_verify(o),
        "compare" => cmd_compare(o),
        "pairs" => cmd_pairs(o),
        _ => {
            cli::reject_option(&cmd);
            cli::usage_error(format_args!("unknown command '{cmd}'"))
        }
    }
}
