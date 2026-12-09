//! `sheetmap`: run a form recipe on a CSV/TSV table, check or explain a recipe, or try
//! one normalizer on a value. See `sheetmap help`.

use sheetmap::{PhoneStyle, Recipe, RecipeError, Table, date, explain, number, phone, run, zip5};
use std::io::{Read, Write};
use std::process::ExitCode;

const HELP: &str = "sheetmap: 표 하나를 다른 양식으로 바꾸는 레시피 실행기

사용법:
  sheetmap run 레시피.json 원본.csv [-o 결과.csv] [--sep comma|tab|semicolon]
               [--out-sep comma|tab|semicolon] [--bom] [--strict]
      레시피대로 바꾼 표를 결과 파일(없으면 표준 출력)에 쓴다. 원본은 UTF-8 CSV/TSV
      (.tsv는 탭), '-'면 표준 입력. 정리하지 못한 값은 그대로 두고 표준 오류에 알린다.
      --strict: 그런 값이 하나라도 있으면 종료 코드 1.
  sheetmap check 레시피.json      레시피가 올바른지 검사한다(종료 코드 0/2).
  sheetmap explain 레시피.json    레시피가 하는 일을 한국어로 한 줄씩 보여 준다.
  sheetmap fmt 레시피.json        레시피를 정해진 순서의 JSON 한 줄로 다시 쓴다.
  sheetmap value 종류 값...       값 하나를 정리해 본다. 종류: phone, phone-digits,
      zip5, number, date [--from 형식]... [--to 형식](기본 YYYY-MM-DD)

종료 코드: 0 성공, 1 --strict에서 정리 못 한 값 있음, 2 잘못된 입력·레시피.
";

fn fail(msg: impl std::fmt::Display) -> ExitCode {
    eprintln!("sheetmap: {msg}");
    ExitCode::from(2)
}

fn read_input(path: &str) -> Result<String, String> {
    let mut bytes = Vec::new();
    if path == "-" {
        std::io::stdin().read_to_end(&mut bytes).map_err(|e| format!("표준 입력을 읽을 수 없어요: {e}"))?;
    } else {
        bytes = std::fs::read(path).map_err(|e| format!("{path}을(를) 읽을 수 없어요: {e}"))?;
    }
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    String::from_utf8(bytes.to_vec()).map_err(|_| {
        format!(
            "{path}은(는) UTF-8 글자가 아니에요. 옛 방식(CP949) 파일이면 엑셀 양식 변환기나 csvfix로 먼저 바꿔 주세요."
        )
    })
}

fn read_recipe(path: &str) -> Result<Recipe, String> {
    let text = read_input(path)?;
    Recipe::from_json(&text).map_err(|e| format!("{path}: {e}"))
}

/// Records of a delimited text (RFC 4180 quoting; CRLF, LF or CR line ends).
fn parse_delimited(text: &str, sep: char) -> Result<Vec<Vec<String>>, String> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut chars = text.chars().peekable();
    let mut quoted = false;
    let mut line = 1usize;
    let mut at_start = true;
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => quoted = false,
                _ => {
                    if c == '\n' {
                        line += 1;
                    }
                    field.push(c);
                }
            }
            continue;
        }
        match c {
            '"' if field.is_empty() => {
                quoted = true;
                at_start = false;
            }
            c if c == sep => {
                row.push(std::mem::take(&mut field));
                at_start = false;
            }
            '\r' | '\n' => {
                if c == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                line += 1;
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
                at_start = true;
            }
            _ => {
                field.push(c);
                at_start = false;
            }
        }
    }
    if quoted {
        return Err(format!("따옴표가 닫히지 않았어요({line}번째 줄 근처)"));
    }
    if !at_start {
        row.push(field);
        rows.push(row);
    }
    Ok(rows)
}

fn write_delimited(t: &Table, sep: char, bom: bool) -> String {
    let mut out = String::new();
    if bom {
        out.push('\u{feff}');
    }
    let eol = if sep == '\t' { "\n" } else { "\r\n" };
    for r in std::iter::once(&t.header).chain(&t.rows) {
        for (i, v) in r.iter().enumerate() {
            if i > 0 {
                out.push(sep);
            }
            if v.contains([sep, '"', '\r', '\n']) {
                out.push('"');
                out.push_str(&v.replace('"', "\"\""));
                out.push('"');
            } else {
                out.push_str(v);
            }
        }
        out.push_str(eol);
    }
    out
}

fn sep_named(name: &str) -> Result<char, String> {
    match name {
        "comma" | "," => Ok(','),
        "tab" | "\\t" => Ok('\t'),
        "semicolon" | ";" => Ok(';'),
        _ => Err(format!("구분자는 comma, tab, semicolon 중 하나예요('{name}')")),
    }
}

fn sep_for(path: &str) -> char {
    let p = path.to_ascii_lowercase();
    if p.ends_with(".tsv") || p.ends_with(".tab") { '\t' } else { ',' }
}

fn why_words(why: &str) -> &'static str {
    match why {
        "phone" => "전화번호로",
        "zip5" => "우편번호 5자리로",
        "date" => "날짜로",
        "number" => "숫자로",
        _ => "",
    }
}

fn cmd_run(args: &[String]) -> ExitCode {
    let mut pos = Vec::new();
    let (mut out_path, mut sep, mut out_sep, mut bom, mut strict) = (None, None, None, false, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = |what: &str| it.next().cloned().ok_or_else(|| format!("{what} 뒤에 값이 필요해요"));
        let r = match a.as_str() {
            "-o" | "--out" => val("-o").map(|v| out_path = Some(v)),
            "--sep" => val("--sep").and_then(|v| sep_named(&v)).map(|c| sep = Some(c)),
            "--out-sep" => val("--out-sep").and_then(|v| sep_named(&v)).map(|c| out_sep = Some(c)),
            "--bom" => {
                bom = true;
                Ok(())
            }
            "--strict" => {
                strict = true;
                Ok(())
            }
            s if s.starts_with("--") => Err(format!("모르는 옵션 {s}")),
            _ => {
                pos.push(a.clone());
                Ok(())
            }
        };
        if let Err(e) = r {
            return fail(e);
        }
    }
    let [recipe_path, table_path] = pos.as_slice() else {
        return fail("사용법: sheetmap run 레시피.json 원본.csv [-o 결과.csv]");
    };
    let recipe = match read_recipe(recipe_path) {
        Ok(r) => r,
        Err(e) => return fail(e),
    };
    let sep = sep.unwrap_or_else(|| sep_for(table_path));
    let mut records = match read_input(table_path).and_then(|t| parse_delimited(&t, sep)) {
        Ok(r) => r,
        Err(e) => return fail(format!("{table_path}: {e}")),
    };
    if records.is_empty() {
        return fail(format!("{table_path}: 표가 비어 있어요(첫 줄이 머리글이어야 해요)"));
    }
    let header = records.remove(0);
    let table = Table { header, rows: records };
    let (out, warnings) = match run(&recipe, &table) {
        Ok(x) => x,
        Err(e @ RecipeError::MissingColumns(_)) => {
            return fail(format!("{e}. 원본 머리글: {}", table.header.join(", ")));
        }
        Err(e) => return fail(e),
    };
    let out_sep = out_sep.unwrap_or_else(|| out_path.as_deref().map(sep_for).unwrap_or(sep));
    let text = write_delimited(&out, out_sep, bom);
    let written = match &out_path {
        Some(p) => std::fs::write(p, text.as_bytes()).map_err(|e| format!("{p}에 쓸 수 없어요: {e}")),
        None => std::io::stdout().write_all(text.as_bytes()).map_err(|e| format!("출력할 수 없어요: {e}")),
    };
    if let Err(e) = written {
        return fail(e);
    }
    for w in &warnings {
        let value = out.rows.get(w.row).and_then(|r| r.get(w.col)).map(String::as_str).unwrap_or("");
        eprintln!(
            "경고: {}번째 줄 '{}' 값 '{}'을(를) {} 정리하지 못해 그대로 두었어요",
            w.row + 1,
            out.header[w.col],
            value,
            why_words(w.why)
        );
    }
    eprintln!("sheetmap: {}줄 → {}줄, 정리 못 한 값 {}개", table.rows.len(), out.rows.len(), warnings.len());
    if strict && !warnings.is_empty() { ExitCode::from(1) } else { ExitCode::SUCCESS }
}

fn cmd_value(args: &[String]) -> ExitCode {
    let Some(kind) = args.first() else {
        return fail("사용법: sheetmap value phone|phone-digits|zip5|number|date 값...");
    };
    let mut from = Vec::new();
    let mut to = String::from("YYYY-MM-DD");
    let mut values = Vec::new();
    let mut it = args[1..].iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--from" | "--to" => {
                let Some(v) = it.next() else { return fail(format!("{a} 뒤에 형식이 필요해요")) };
                if a == "--from" {
                    from.push(v.clone());
                } else {
                    to = v.clone();
                }
            }
            _ => values.push(a.clone()),
        }
    }
    let mut bad = false;
    for v in &values {
        let r = match kind.as_str() {
            "phone" => phone(v, PhoneStyle::Hyphen),
            "phone-digits" => phone(v, PhoneStyle::Digits),
            "zip5" => zip5(v),
            "number" => number(v),
            "date" => date(v, &from, &to),
            k => return fail(format!("모르는 종류 '{k}'")),
        };
        match r {
            Some(x) => println!("{x}"),
            None => {
                bad = true;
                println!("{v}\t(정리 못 함)");
            }
        }
    }
    if bad { ExitCode::from(1) } else { ExitCode::SUCCESS }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        print!("{HELP}");
        return ExitCode::from(2);
    };
    let rest = &args[1..];
    let one = |f: &dyn Fn(Recipe) -> ExitCode| match rest {
        [p] => match read_recipe(p) {
            Ok(r) => f(r),
            Err(e) => fail(e),
        },
        _ => fail(format!("사용법: sheetmap {cmd} 레시피.json")),
    };
    match cmd.as_str() {
        "run" => cmd_run(rest),
        "check" => one(&|r| {
            println!(
                "레시피 버전 {}: 출력 열 {}개, 줄 단계 {}개, 읽는 원본 열 {}개",
                r.version,
                r.columns.len(),
                r.rows.len(),
                sheetmap::sources(&r).len()
            );
            ExitCode::SUCCESS
        }),
        "explain" => one(&|r| {
            println!("{}", explain(&r));
            ExitCode::SUCCESS
        }),
        "fmt" => one(&|r| {
            println!("{}", r.to_json());
            ExitCode::SUCCESS
        }),
        "value" => cmd_value(rest),
        "help" | "-h" | "--help" => {
            print!("{HELP}");
            ExitCode::SUCCESS
        }
        "--version" | "-V" => {
            println!("sheetmap {} (recipe version {})", env!("CARGO_PKG_VERSION"), sheetmap::VERSION);
            ExitCode::SUCCESS
        }
        other => fail(format!("모르는 명령 '{other}'. sheetmap help를 보세요.")),
    }
}
