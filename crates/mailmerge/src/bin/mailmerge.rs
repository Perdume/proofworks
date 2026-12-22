//! `mailmerge`: personalised group texts and e-mails from a list (문구 만들기).

use std::io::Write;
use std::process::exit;

use mailmerge::json::{self, Json};
use mailmerge::{Book, Channel, Kind, Options, Severity, Target, findings, measure, read, wasm};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
mailmerge: 이름 넣은 단체 문자·메일 문구 만들기 (조사 자동, 바이트 확인)

사용법:
  mailmerge check [옵션] [--json] [--fail-on 수준] 명단...
      명단의 사람마다 문구를 만들어 확인할 점을 보여 줘요(조사, 바이트, 이모지,
      빈 칸, 번호·주소). --json이면 웹 페이지가 받는 보고서를 명단마다 한 줄로 써요.
  mailmerge make [옵션] [-o 결과파일] 명단
      사람마다 만든 문구를 엑셀(.xlsx) 또는 CSV로 저장해요. 기본 파일 이름은
      '<명단 이름> 문구.xlsx'(지금 폴더)이고, -o - 는 CSV를 표준출력으로 써요.
      CSV에서는 엑셀이 수식으로 읽을 칸(=1+1, @SUM(...)) 앞에 '를 붙이고 알려 줘요.
  mailmerge count [--json] [문구...]
      문구 하나의 바이트와 단문(SMS)·장문(LMS) 판정. 문구가 없으면 표준입력 전체가
      문구 하나예요.
  mailmerge columns [--json] 명단...
      명단의 시트, 열 이름이 있는 줄, 열 이름, 받는 사람 열을 보여 줘요.

명단: .xlsx, .xls(엑셀 97-2003, HTML 표), .csv, .tsv, .txt(어떤 한국어 인코딩이든).
      - 는 표준입력.

옵션:
  -t, --template 문구       보낼 문구. 열 이름은 {이름}, 칸이 비었을 때 쓸 말은
                            {직함|고객}, 조사는 {이름}이/가 {이름}을(를) {이름}(으)로처럼
  -T, --template-file 파일  문구를 파일(UTF-8)에서 읽기
  -s, --subject 제목        장문(LMS)·메일 제목 (열 이름을 넣을 수 있어요)
      --email               메일로 보내기: 받는 사람은 메일 주소, 바이트는 세지 않음
      --to 열이름           받는 사람 번호(주소)가 든 열 (기본: 찾아서 고름. 그런 열이
                            여러 개면 하나를 고르라고 알려 줘요)
      --fix-josa            {이름}이처럼 한 가지로 쓴 조사도 받침에 맞추기
      --sheet 번호|이름     읽을 시트 (기본: 숨기지 않은 첫 시트)
      --header-row 줄       열 이름이 있는 줄 번호 (기본: 찾아서 고름)
      --format xlsx|csv     make 결과 형식 (기본: -o 파일의 확장자, 없으면 xlsx)
  -o, --output 파일         make 결과 파일
      --opts JSON           웹 페이지가 보내는 옵션 객체 (template, subject, channel,
                            to, fix_josa, sheet(0부터), header_row, target, preview, fail_on)
      --json                결과를 JSON 한 줄로
      --fail-on 수준        check가 종료 코드 1을 낼 수준: low, medium, high(기본), never
  -h, --help                이 도움말
  -V, --version             버전

조사는 받침에 따라 골라요. 숫자는 읽는 소리로(3 삼, 10 십, 1,000 천), 날짜는 일,
시각은 시·분으로(2026-03-05은, 14:05이), 대문자는 글자 이름으로(KT 티), 괄호 뒤는 괄호
앞 말로(김민수(3반)가), 띄어 쓴 대괄호는 안의 말로(신청한 [요가]가) 정해요. 읽는 법을 알
수 없는 말(Smith, NAVER, 10KG) 뒤에는 이(가)처럼 두 가지를 함께 쓰고 알려 줘요.

바이트는 문자 서비스처럼 EUC-KR로 세요: 한글·기호 2, 영문·숫자·빈칸·줄바꿈 1.
90바이트까지 단문(SMS), 2,000바이트까지 장문(LMS, 제목 40바이트까지)이에요.

종료 코드:
  0  check: --fail-on 수준 이상의 확인할 점이 없음. make·columns: 성공. count: 보낼 수 있음
  1  check: --fail-on 수준 이상의 확인할 점이 있음, 명단을 읽을 수 없음.
     count: 이모지나 보낼 수 없는 글자가 있거나 2,000바이트를 넘음
  2  사용법 오류, 파일을 찾거나 쓸 수 없음
";

/// Writes to standard output. A reader that has gone away (`| head`) is no error: the exit
/// code still says what was found.
fn write_out(bytes: &[u8]) {
    let mut o = std::io::stdout().lock();
    if let Err(e) = o.write_all(bytes).and_then(|()| o.flush()) {
        if e.kind() != std::io::ErrorKind::BrokenPipe {
            cli::fatal(format_args!("표준출력에 쓰지 못했어요: {e}"));
        }
    }
}

/// `println!` through [`write_out`].
macro_rules! out {
    ($($a:tt)*) => { write_out(format!("{}\n", format_args!($($a)*)).as_bytes()) };
}

struct Args {
    cmd: String,
    opts: Options,
    opts_json: Option<String>,
    sheet_name: Option<String>,
    json: bool,
    output: Option<String>,
    format: Option<Target>,
    files: Vec<String>,
}

fn value(it: &mut impl Iterator<Item = String>, flag: &str) -> String {
    it.next().unwrap_or_else(|| cli::usage_error(format_args!("option '{flag}' needs a value")))
}

fn parse_args() -> Args {
    let mut it = cli::args().skip(1);
    let cmd = match it.next() {
        Some(c) => c,
        None => {
            cli::stdin_or_usage(USAGE);
            cli::usage_error("명령을 써 주세요: check, make, count, columns");
        }
    };
    if !matches!(cmd.as_str(), "check" | "make" | "count" | "columns") {
        cli::reject_option(&cmd);
        cli::usage_error(format_args!("모르는 명령 '{cmd}' (check, make, count, columns)"));
    }
    let mut a = Args {
        cmd,
        opts: Options::default(),
        opts_json: None,
        sheet_name: None,
        json: false,
        output: None,
        format: None,
        files: Vec::new(),
    };
    while let Some(x) = it.next() {
        match x.as_str() {
            "--" => {
                a.files.extend(it.by_ref());
            }
            "-t" | "--template" => a.opts.template = value(&mut it, &x),
            "-T" | "--template-file" => {
                let p = value(&mut it, &x);
                a.opts.template = match std::fs::read(&p) {
                    Ok(b) => String::from_utf8(b)
                        .unwrap_or_else(|_| cli::fatal(format_args!("{p}: UTF-8 글자 파일이 아니에요")))
                        .trim_start_matches('\u{feff}')
                        .trim_end_matches(['\r', '\n'])
                        .to_string(),
                    Err(e) => cli::fatal(format_args!("{p}: {e}")),
                }
            }
            "-s" | "--subject" => a.opts.subject = value(&mut it, &x),
            "--email" => a.opts.channel = Channel::Email,
            "--to" => a.opts.to = Some(value(&mut it, &x)),
            "--fix-josa" => a.opts.fix_josa = true,
            "--sheet" => {
                let v = value(&mut it, &x);
                match v.parse::<usize>() {
                    Ok(n) if n >= 1 => a.opts.sheet = Some(n - 1),
                    _ => a.sheet_name = Some(v),
                }
            }
            "--header-row" => {
                let v = value(&mut it, &x);
                match v.parse::<usize>() {
                    Ok(n) if n >= 1 => a.opts.header_row = Some(n - 1),
                    _ => cli::usage_error(format_args!("--header-row needs a row number from 1, not '{v}'")),
                }
            }
            "--format" => {
                let v = value(&mut it, &x);
                a.format = Some(
                    Target::from_code(&v)
                        .unwrap_or_else(|| cli::usage_error(format_args!("--format is xlsx or csv, not '{v}'"))),
                );
            }
            "-o" | "--output" => a.output = Some(value(&mut it, &x)),
            "--opts" => a.opts_json = Some(value(&mut it, &x)),
            "--json" => a.json = true,
            "--fail-on" => {
                let v = value(&mut it, &x);
                a.opts.fail_on = match v.as_str() {
                    "never" => None,
                    s => Some(Severity::from_code(s).unwrap_or_else(|| {
                        cli::usage_error(format_args!("--fail-on is low, medium, high or never, not '{v}'"))
                    })),
                };
            }
            _ => {
                if x.len() > 1 && x.starts_with('-') && x != "-" {
                    cli::usage_error(format_args!("unknown option '{x}'"));
                }
                a.files.push(x);
            }
        }
    }
    if matches!(a.cmd.as_str(), "check" | "make") && a.opts.template.is_empty() && a.opts_json.is_none() {
        cli::usage_error("보낼 문구를 주세요: -t 문구 또는 -T 파일");
    }
    a
}

/// The options object for the library: `--opts` as given, else the flags as JSON.
fn opts_text(a: &Args, book: Option<&Book>) -> String {
    if let Some(j) = &a.opts_json {
        return j.clone();
    }
    let o = &a.opts;
    let mut sheet = o.sheet;
    if let (Some(name), Some(b)) = (&a.sheet_name, book) {
        match b.sheets.iter().position(|s| &s.name == name) {
            Some(i) => sheet = Some(i),
            None => cli::usage_error(format_args!("'{}'에 '{name}' 시트가 없어요", b.name)),
        }
    }
    let mut obj = json::Obj::new()
        .str("template", &o.template)
        .str("subject", &o.subject)
        .str("channel", o.channel.code())
        .str("to", o.to.as_deref().unwrap_or(""))
        .bool("fix_josa", o.fix_josa)
        .str("fail_on", o.fail_on.map_or("never", Severity::code));
    if let Some(s) = sheet {
        obj = obj.num("sheet", s);
    }
    if let Some(h) = o.header_row {
        obj = obj.num("header_row", h + 1);
    }
    obj.end()
}

fn read_file(path: &str) -> Result<Vec<u8>, String> {
    if path == "-" {
        return Ok(cli::read_stdin(USAGE));
    }
    std::fs::read(path).map_err(|e| format!("{path}: {e}"))
}

fn open(path: &str) -> Result<Book, (i32, String)> {
    let bytes = read_file(path).map_err(|e| (cli::EXIT_USAGE, e))?;
    read::read(path, &bytes).map_err(|p| (cli::EXIT_FAIL, format!("{path}: {}", p.message)))
}

/// The findings, each per-person one with its first five people's notes.
fn print_findings(m: &mailmerge::Merged) {
    let found = findings(m);
    if found.is_empty() {
        out!("확인할 점: 없음");
        return;
    }
    out!("확인할 점:");
    for f in &found {
        out!("  [{}] {}", f.check.severity().label(), f.message);
        if f.lines.is_empty() {
            continue;
        }
        let notes = m.messages.iter().flat_map(|msg| msg.notes.iter().map(move |n| (msg.line, n)));
        for (line, n) in notes.filter(|(_, n)| n.check == f.check).take(5) {
            out!("      {line}행: {}", n.message);
        }
    }
}

fn describe(path: &str, book: &Book, report: &Json) {
    let list = report.get("list").unwrap_or(&Json::Null);
    let n = |v: Option<&Json>| v.and_then(Json::as_usize).unwrap_or(0);
    let sheet = n(list.get("sheet"));
    let sheet_name = book.sheets.get(sheet).map(|s| s.name.as_str()).unwrap_or("");
    let where_ = if book.kind == "text" { String::new() } else { format!("시트 '{sheet_name}', ") };
    out!("명단: {path} ({where_}열 이름 {}행, {}명)", n(list.get("header_row")), n(list.get("rows")));
    if list.get("header_sure").and_then(Json::as_bool) == Some(false) {
        out!("열 이름: 있는 줄을 확실히 찾지 못함 (--header-row 로 고를 수 있어요)");
    }
    let to = report.get("to").and_then(|t| t.get("column")).and_then(Json::as_str);
    let ch = report.get("channel").and_then(Json::as_str).unwrap_or("sms");
    match to {
        Some(c) => out!("받는 사람: '{c}' 열 ({})", if ch == "email" { "메일" } else { "문자" }),
        None => out!("받는 사람: 열을 찾지 못함 (--to 로 고를 수 있어요)"),
    }
    let c = report.get("counts").unwrap_or(&Json::Null);
    if ch == "sms" {
        out!(
            "문구: 단문(SMS) {}명 · 장문(LMS) {}명 · 너무 긺 {}명 (가장 긴 문구 {}바이트)",
            n(c.get("sms")),
            n(c.get("lms")),
            n(c.get("too_long")),
            n(c.get("max_bytes"))
        );
    } else {
        out!("문구: {}명", n(c.get("messages")));
    }
}

fn show_fixed(report: &Json) {
    if let Some(f) = report.get("template").and_then(|t| t.get("fixed")).and_then(Json::as_str) {
        out!("\n고친 문구 제안:\n  {}", f.replace('\n', "\n  "));
    }
}

fn show_preview(report: &Json, k: usize) {
    let Some(msgs) = report.get("messages").and_then(Json::as_array) else { return };
    if msgs.is_empty() {
        return;
    }
    out!("\n미리 보기 (처음 {}명):", k.min(msgs.len()));
    for m in msgs.iter().take(k) {
        let s = |key: &str| m.get(key).and_then(Json::as_str).unwrap_or("");
        let line = m.get("line").and_then(Json::as_usize).unwrap_or(0);
        let bytes = m.get("bytes").and_then(Json::as_usize).unwrap_or(0);
        let kind = m.get("kind").and_then(Json::as_str).map(|k| match k {
            "sms" => Kind::Sms.label(),
            "lms" => Kind::Lms.label(),
            _ => Kind::TooLong.label(),
        });
        let size = kind.map(|k| format!(" · {bytes}바이트 {k}")).unwrap_or_default();
        out!("  {line}행 {}{size}", s("to"));
        if !s("subject").is_empty() {
            out!("    제목: {}", s("subject"));
        }
        out!("    {}", s("text").replace('\n', "\n    "));
    }
}

fn cmd_check(a: &Args) -> i32 {
    if a.files.is_empty() {
        cli::usage_error("명단 파일을 써 주세요");
    }
    let mut code = cli::EXIT_OK;
    for (i, path) in a.files.iter().enumerate() {
        let book = match open(path) {
            Ok(b) => b,
            Err((c, msg)) => {
                if a.json {
                    out!("{}", cli::json_line(path, false, &[], &format!("{{\"error\":{}}}", cli::json_str(&msg))));
                } else {
                    eprintln!("{}: {msg}", cli::tool());
                }
                code = code.max(c);
                continue;
            }
        };
        let (meta, _) = wasm::merge_json(&book, &opts_text(a, Some(&book)));
        let report = json::parse(&meta).unwrap_or(Json::Null);
        let ok = report.get("ok").and_then(Json::as_bool).unwrap_or(false);
        if !ok {
            code = code.max(cli::EXIT_FAIL);
        }
        if a.json {
            // the page's report with `input` in front
            out!("{{\"input\":{},{}", cli::json_str(path), &meta[1..]);
            continue;
        }
        if i > 0 {
            out!("");
        }
        describe(path, &book, &report);
        let o = Options::from_json(&json::parse(&opts_text(a, Some(&book))).unwrap_or(Json::Null));
        let list = read::list(&book, o.sheet, o.header_row);
        print_findings(&mailmerge::merge(&list, &o));
        show_fixed(&report);
        show_preview(&report, 3);
    }
    code
}

fn cmd_make(a: &Args) -> i32 {
    let [path] = a.files.as_slice() else { cli::usage_error("make는 명단 파일 하나를 받아요") };
    let book = match open(path) {
        Ok(b) => b,
        Err((c, msg)) => {
            eprintln!("{}: {msg}", cli::tool());
            return c;
        }
    };
    let mut text = opts_text(a, Some(&book));
    let target = a.format.unwrap_or(match a.output.as_deref() {
        Some("-") => Target::Csv,
        Some(o) if o.to_ascii_lowercase().ends_with(".csv") => Target::Csv,
        _ => Target::Xlsx,
    });
    let mut j = json::parse(&text).unwrap_or(Json::Null);
    if j.get("target").is_none() {
        if let Json::Object(m) = &mut j {
            m.insert(String::from("target"), Json::String(String::from(target.code())));
        }
        text.pop();
        text.push_str(&format!("{}\"target\":\"{}\"}}", if text.len() > 1 { "," } else { "" }, target.code()));
    }
    let (meta, bytes) = wasm::merge_json(&book, &text);
    let report = json::parse(&meta).unwrap_or(Json::Null);
    let output = report.get("output").unwrap_or(&Json::Null);
    let filename = output.get("filename").and_then(Json::as_str).unwrap_or("문구.xlsx").to_string();
    let guarded = output.get("guarded").and_then(Json::as_usize).unwrap_or(0);
    if guarded > 0 {
        eprintln!("{}: 엑셀이 수식으로 읽을 {guarded}칸 앞에 '를 붙였어요 (.xlsx에는 붙이지 않아요)", cli::tool());
    }
    let out = a.output.clone().unwrap_or(filename);
    if out == "-" {
        write_out(&bytes);
        return cli::EXIT_OK;
    }
    if let Err(e) = std::fs::write(&out, &bytes) {
        cli::fatal(format_args!("{out}: {e}"));
    }
    if a.json {
        out!("{{\"input\":{},{}", cli::json_str(path), &meta[1..]);
        return cli::EXIT_OK;
    }
    describe(path, &book, &report);
    let o = Options::from_json(&j);
    let list = read::list(&book, o.sheet, o.header_row);
    print_findings(&mailmerge::merge(&list, &o));
    out!("\n저장했어요: {out}");
    cli::EXIT_OK
}

fn cmd_count(a: &Args) -> i32 {
    let texts: Vec<String> = if a.files.is_empty() {
        let t = String::from_utf8_lossy(&cli::read_stdin(USAGE)).into_owned();
        vec![t.strip_suffix('\n').map(|s| s.strip_suffix('\r').unwrap_or(s)).unwrap_or(&t).to_string()]
    } else {
        a.files.clone()
    };
    let mut code = cli::EXIT_OK;
    for t in &texts {
        let text = t.replace("\r\n", "\n");
        let m = measure::measure(&text);
        let kind = Kind::of(m.bytes);
        let mut found: Vec<(&str, &str, String)> = Vec::new();
        if !m.emoji.is_empty() {
            found.push(("emoji", "high", format!("이모지가 있어 문자가 가지 않아요: {}", m.emoji.join(" "))));
        }
        if !m.unencodable.is_empty() {
            found.push((
                "unencodable",
                "high",
                format!("문자로 보낼 수 없는 글자가 있어요: {}", m.unencodable.join(" ")),
            ));
        }
        if kind == Kind::TooLong {
            found.push(("too-long", "high", format!("{}바이트: 2,000바이트까지 한 번에 보낼 수 있어요", m.bytes)));
        }
        if !m.non_ksx.is_empty() {
            found.push((
                "non-ksx",
                "medium",
                format!("일부 휴대폰에서 ?로 보일 수 있는 글자: {}", m.non_ksx.join(" ")),
            ));
        }
        if kind == Kind::Lms {
            found.push(("lms", "low", format!("{}바이트: 장문(LMS)으로 가요", m.bytes)));
        }
        let ok = !found.iter().any(|f| f.1 == "high");
        if !ok {
            code = cli::EXIT_FAIL;
        }
        if a.json {
            let fs: Vec<String> =
                found.iter().map(|(id, sev, msg)| cli::finding_json(&format!("mailmerge/{id}"), sev, msg)).collect();
            let rest = json::Obj::new().num("bytes", m.bytes).num("chars", m.chars).str("kind", kind.code()).end();
            out!("{}", cli::json_line(t, ok, &fs, &rest));
        } else {
            out!("{}바이트 · {} · {}자", m.bytes, kind.label(), m.chars);
            for (_, sev, msg) in &found {
                out!("  [{}] {msg}", Severity::from_code(sev).map_or("", Severity::label));
            }
        }
    }
    code
}

fn cmd_columns(a: &Args) -> i32 {
    if a.files.is_empty() {
        cli::usage_error("명단 파일을 써 주세요");
    }
    let mut code = cli::EXIT_OK;
    for path in &a.files {
        let book = match open(path) {
            Ok(b) => b,
            Err((c, msg)) => {
                if a.json {
                    out!("{}", cli::json_line(path, false, &[], &format!("{{\"error\":{}}}", cli::json_str(&msg))));
                } else {
                    eprintln!("{}: {msg}", cli::tool());
                }
                code = code.max(c);
                continue;
            }
        };
        let info = wasm::load_json(&book, &opts_text(a, Some(&book)));
        if a.json {
            out!("{}", cli::json_line(path, true, &[], &info));
            continue;
        }
        let j = json::parse(&info).unwrap_or(Json::Null);
        let list = j.get("list").unwrap_or(&Json::Null);
        let n = |v: Option<&Json>| v.and_then(Json::as_usize).unwrap_or(0);
        out!("명단: {path} ({}{})", book.kind, book.encoding.map(|e| format!(", {e}")).unwrap_or_default());
        if book.kind != "text" {
            for (i, s) in book.sheets.iter().enumerate() {
                let mark = if i == n(list.get("sheet")) { "*" } else { " " };
                out!("  {mark} 시트 {}: {}{}", i + 1, s.name, if s.hidden { " (숨김)" } else { "" });
            }
        }
        out!("열 이름: {}행, 사람: {}명", n(list.get("header_row")), n(list.get("rows")));
        let first: Vec<String> = j
            .get("preview")
            .and_then(Json::as_array)
            .and_then(|p| p.first())
            .and_then(|r| r.get("cells"))
            .and_then(Json::as_array)
            .map(|c| c.iter().filter_map(Json::as_str).map(String::from).collect())
            .unwrap_or_default();
        for (i, c) in list.get("columns").and_then(Json::as_array).unwrap_or(&[]).iter().enumerate() {
            let sample = first.get(i).map(String::as_str).unwrap_or("");
            out!("  {{{}}}  예: {sample}", c.as_str().unwrap_or(""));
        }
        for (k, label) in [("phone_column", "휴대폰 번호 열"), ("email_column", "메일 주소 열")] {
            if let Some(c) = j.get(k).and_then(Json::as_str) {
                out!("{label}: {c}");
            }
        }
    }
    code
}

fn main() {
    cli::std_flags(USAGE);
    let a = parse_args();
    let code = match a.cmd.as_str() {
        "check" => cmd_check(&a),
        "make" => cmd_make(&a),
        "count" => cmd_count(&a),
        _ => cmd_columns(&a),
    };
    exit(code);
}
