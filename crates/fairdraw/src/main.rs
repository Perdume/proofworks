//! `fairdraw`: the 공정한 추첨기 from the command line (the same engine as the offline web
//! page).
use std::io::Read;
use std::process::exit;

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "fairdraw - 공정한 추첨기: 아무도 미리 정할 수 없고 누구나 다시 확인하는 추첨

사용법:
  fairdraw roster FILE [--columns 1,3] [--sheet N] [--no-header] [--phone full]
  fairdraw announce PLAN.json --keep KEEP.txt
  fairdraw draw KEEP.txt [--value 공개값] [--notice]
  fairdraw verify RECORD.txt [--published 약속번호]
  fairdraw run OP INPUT [--opts JSON] [--out FILE]

roster    명단 파일(.xlsx, CSV/TSV, 텍스트; UTF-8·CP949)을 한 줄에 한 명으로 씁니다.
          --columns는 쓸 칸 번호(1부터), 전화번호는 뒤 4자리만 남깁니다(--phone full이면 그대로).
announce  추첨 계획 JSON으로 약속 공지문을 쓰고 보관 파일(비밀 포함)을 KEEP.txt에 저장합니다.
          PLAN.json: {\"title\": \"송년회 경품\", \"notes\": [\"12월 19일\"],
                      \"kind\": {\"name\": \"pick\", \"count\": 3}, \"beacon_format\": \"numbers\",
                      \"beacon\": \"2026-12-19 동행복권 로또 6/45 제1255회 당첨번호\",
                      \"roster\": \"김민수\\n이서연\\n...\", \"secret\": \"32자리 16진수\"}
          secret을 빼면 /dev/urandom에서 128비트 비밀을 만듭니다.
          kind.name: pick(count), order, tiers(tiers: [{size, label}]), groups(groups), assign(slots 필요)
draw      보관 파일과 공개 값으로 추첨해 검증 기록을 씁니다(--notice면 결과 공지문).
verify    검증 기록(또는 기록이 끝에 붙은 공지문)을 다시 계산해 확인합니다.
          --published에 추첨 전에 공지된 약속 번호(앞 16자리 이상)를 주세요.
run       웹 페이지와 같은 작업(read, list, beacon, announce, load, draw, verify)을 그대로 부릅니다:
          메타데이터 JSON을 표준출력에, 만든 바이트를 --out에 씁니다.
FILE, INPUT이 -이면 표준입력을 읽습니다. 형식과 알고리즘: crates/drawproof/SPEC.md

options:
  -h, --help     이 도움말
  -V, --version  버전

종료 코드: 0 성공(verify: 모든 확인 통과), 1 거부(verify: 맞지 않음, 그 밖: 입력을 쓸 수 없음),
2 사용법 또는 입출력 오류
";

const VALUE_OPTS: &[&str] = &["--columns", "--sheet", "--phone", "--keep", "--value", "--published", "--opts", "--out"];
const BOOL_OPTS: &[&str] = &["--no-header", "--notice"];

struct Args {
    ops: Vec<String>,
    vals: Vec<(String, String)>,
    flags: Vec<String>,
}

impl Args {
    fn get(&self, k: &str) -> Option<&str> {
        self.vals.iter().rev().find(|(a, _)| a == k).map(|(_, v)| v.as_str())
    }
    fn has(&self, k: &str) -> bool {
        self.flags.iter().any(|f| f == k)
    }
}

fn parse_args() -> Args {
    let mut a = Args { ops: Vec::new(), vals: Vec::new(), flags: Vec::new() };
    let mut it = std::env::args().skip(1);
    let mut rest = false;
    while let Some(x) = it.next() {
        if rest {
            a.ops.push(x);
        } else if x == "--" {
            rest = true;
        } else if let Some((k, v)) = x.split_once('=').filter(|(k, _)| VALUE_OPTS.contains(k)) {
            a.vals.push((k.to_string(), v.to_string()));
        } else if VALUE_OPTS.contains(&x.as_str()) {
            match it.next() {
                Some(v) => a.vals.push((x, v)),
                None => cli::usage_error(format!("option '{x}' needs a value")),
            }
        } else if BOOL_OPTS.contains(&x.as_str()) {
            a.flags.push(x);
        } else if x.starts_with("--") && x.len() > 2 {
            cli::usage_error(format!("unknown option '{x}'"));
        } else {
            a.ops.push(x);
        }
    }
    a
}

fn read(path: &str) -> Vec<u8> {
    if path == "-" {
        cli::stdin_or_usage(USAGE);
        let mut v = Vec::new();
        std::io::stdin().read_to_end(&mut v).unwrap_or_else(|e| cli::fatal(format!("stdin: {e}")));
        return v;
    }
    std::fs::read(path).unwrap_or_else(|e| cli::fatal(format!("{path}: {e}")))
}

fn write(path: &str, data: &[u8]) {
    std::fs::write(path, data).unwrap_or_else(|e| cli::fatal(format!("{path}: {e}")));
}

/// Run an operation; on an error in its metadata, print it and exit 1.
fn op(name: &str, input: &[u8], opts: &str) -> (jsonguard::Value, fairdraw::Output) {
    let o = fairdraw::run(name, input, opts.as_bytes());
    let j = fairdraw::jv::parse(o.meta.as_bytes()).unwrap_or_else(|e| cli::fatal(e));
    if let Some(e) = fairdraw::jv::get(&j, "error").and_then(fairdraw::jv::as_str) {
        eprintln!("{}: {e}", cli::NAME);
        exit(cli::EXIT_FAIL);
    }
    (j, o)
}

/// The plan with a fresh 128-bit secret from the system's random source added.
fn with_secret(plan: &[u8]) -> Vec<u8> {
    let mut b = [0u8; 16];
    match std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)) {
        Ok(()) => {}
        Err(_) => cli::fatal("no system random source here: give \"secret\" (32 hex digits) in the plan"),
    }
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    let text = String::from_utf8_lossy(plan);
    let t = text.trim_end();
    let Some(body) = t.strip_suffix('}') else { return plan.to_vec() };
    let sep = if body.trim_end().ends_with('{') { "" } else { "," };
    format!("{body}{sep}\"secret\":\"{hex}\"}}").into_bytes()
}

fn one(a: &Args, what: &str) -> String {
    match a.ops.get(1) {
        Some(p) if a.ops.len() == 2 => p.clone(),
        Some(_) => cli::usage_error(format!("{} takes one {what}", a.ops[0])),
        None => cli::usage_error(format!("{} needs {what}", a.ops[0])),
    }
}

fn main() {
    cli::std_flags(USAGE);
    let a = parse_args();
    let Some(cmd) = a.ops.first().cloned() else {
        eprint!("{USAGE}");
        exit(cli::EXIT_USAGE);
    };
    let s = fairdraw::jv::string;
    match cmd.as_str() {
        "roster" => {
            let path = one(&a, "FILE");
            let mut opts = format!("{{\"name\":{}", s(&path));
            if let Some(c) = a.get("--columns") {
                let cols: Result<Vec<usize>, _> = c.split(',').map(|x| x.trim().parse::<usize>()).collect();
                match cols {
                    Ok(v) if v.iter().all(|&n| n >= 1) => opts.push_str(&format!(
                        ",\"columns\":[{}]",
                        v.iter().map(|n| (n - 1).to_string()).collect::<Vec<_>>().join(",")
                    )),
                    _ => cli::usage_error("--columns takes column numbers from 1, like 1,3"),
                }
            }
            if let Some(n) = a.get("--sheet") {
                match n.parse::<usize>() {
                    Ok(n) if n >= 1 => opts.push_str(&format!(",\"sheet\":{}", n - 1)),
                    _ => cli::usage_error("--sheet takes a sheet number from 1"),
                }
            }
            if a.has("--no-header") {
                opts.push_str(",\"header\":false");
            }
            if let Some(p) = a.get("--phone") {
                opts.push_str(&format!(",\"phone\":{}", s(p)));
            }
            opts.push('}');
            let (j, _) = op("read", &read(&path), &opts);
            for n in fairdraw::jv::arr_of(&j, "notes").iter().filter_map(fairdraw::jv::as_str) {
                eprintln!("{}: {n}", cli::NAME);
            }
            if let Some(e) = fairdraw::jv::get(&j, "list").and_then(|l| fairdraw::jv::get(l, "error")).and_then(fairdraw::jv::as_str) {
                eprintln!("{}: {e}", cli::NAME);
                exit(cli::EXIT_FAIL);
            }
            print!("{}", fairdraw::jv::str_of(&j, "text"));
        }
        "announce" => {
            let path = one(&a, "PLAN.json");
            let keep = a.get("--keep").unwrap_or_else(|| cli::usage_error("announce needs --keep KEEP.txt (the keep file holds the secret)"));
            let mut plan = read(&path);
            let has_secret = fairdraw::jv::parse(&plan).map(|v| fairdraw::jv::get(&v, "secret").is_some()).unwrap_or(true);
            if !has_secret {
                plan = with_secret(&plan);
            }
            let (j, _) = op("announce", &plan, "{}");
            write(keep, fairdraw::jv::str_of(&j, "keep").as_bytes());
            print!("{}", fairdraw::jv::str_of(&j, "notice"));
        }
        "draw" => {
            let path = one(&a, "KEEP.txt");
            let keep = String::from_utf8(read(&path)).unwrap_or_else(|_| {
                eprintln!("{}: {path}: not UTF-8", cli::NAME);
                exit(cli::EXIT_FAIL)
            });
            let input = format!("{{\"keep\":{},\"beacon_value\":{}}}", s(&keep), s(a.get("--value").unwrap_or("")));
            let (j, o) = op("draw", input.as_bytes(), "{}");
            if a.has("--notice") {
                print!("{}", fairdraw::jv::str_of(&j, "notice"));
            } else {
                print!("{}", String::from_utf8_lossy(&o.data));
            }
        }
        "verify" => {
            let path = one(&a, "RECORD.txt");
            let opts = format!("{{\"published\":{}}}", s(a.get("--published").unwrap_or("")));
            let o = fairdraw::run("verify", &read(&path), opts.as_bytes());
            let j = fairdraw::jv::parse(o.meta.as_bytes()).unwrap_or_else(|e| cli::fatal(e));
            if let Some(e) = fairdraw::jv::get(&j, "error").and_then(fairdraw::jv::as_str) {
                eprintln!("{}: {e}", cli::NAME);
                exit(cli::EXIT_FAIL);
            }
            let ok = fairdraw::jv::bool_of(&j, "ok", false);
            if let Some(t) = fairdraw::jv::get(&j, "title").and_then(fairdraw::jv::as_str) {
                println!("{t}");
            }
            for c in fairdraw::jv::arr_of(&j, "checks") {
                let mark = if fairdraw::jv::bool_of(c, "ok", false) { "통과" } else { "실패" };
                println!("  [{mark}] {}: {}", fairdraw::jv::str_of(c, "label"), fairdraw::jv::str_of(c, "text"));
            }
            for w in fairdraw::jv::arr_of(&j, "warnings") {
                println!("  [주의] {}", fairdraw::jv::str_of(w, "text"));
            }
            if ok {
                for l in fairdraw::jv::arr_of(&j, "result_lines").iter().filter_map(fairdraw::jv::as_str) {
                    println!("  {l}");
                }
                if !fairdraw::jv::bool_of(&j, "published_checked", false) {
                    println!("  [주의] 공지된 약속 번호와 비교하지 않았어요 (--published)");
                }
            }
            println!("{}", if ok { "결과: 같은 결과가 나왔어요" } else { "결과: 기록이 맞지 않아요" });
            exit(if ok { cli::EXIT_OK } else { cli::EXIT_FAIL });
        }
        "run" => {
            if a.ops.len() != 3 {
                cli::usage_error("run takes OP and INPUT");
            }
            let opts = a.get("--opts").unwrap_or("{}");
            let o = fairdraw::run(&a.ops[1], &read(&a.ops[2]), opts.as_bytes());
            println!("{}", o.meta);
            if let Some(out) = a.get("--out") {
                write(out, &o.data);
            }
            let failed = fairdraw::jv::parse(o.meta.as_bytes())
                .map(|j| fairdraw::jv::get(&j, "error").is_some() || (a.ops[1] == "verify" && !fairdraw::jv::bool_of(&j, "ok", false)))
                .unwrap_or(true);
            exit(if failed { cli::EXIT_FAIL } else { cli::EXIT_OK });
        }
        other => cli::usage_error(format!("unknown command '{other}'")),
    }
}
