//! `sheetmerge`: many Excel and CSV files into one table.

use std::process::ExitCode;

use sheetmerge::json::{self, Json};
use sheetmerge::tablediff::header_key;
use sheetmerge::{
    Book, Edits, Kind, MergeSettings, PlanOptions, SheetMode, Target, commas, merge, plan, read_all, report, wasm,
    write,
};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
sheetmerge: many Excel and CSV files into one table

usage:
  sheetmerge plan [PLAN OPTIONS] [--json] FILE...
      Which tables are taken, where their header rows are and how their columns
      line up (in Korean; --json for what the web page gets).
  sheetmerge merge [PLAN OPTIONS] [COLUMN OPTIONS] [WRITE OPTIONS] [-o OUT] FILE...
      Stack the rows of every table under one header and write OUT (default:
      '합친 표 (N개 파일).xlsx' in the current folder; - for standard output).

FILE: .xlsx, .xlsm, .csv, .tsv, .txt (any Korean encoding), or a .zip of those.

plan options:
  --sheets first|all|same   first visible sheet (default), every visible sheet,
                            or the sheets named --sheet-name (default: the name
                            most workbooks have)
  --sheet-name NAME
  --hidden                  take hidden sheets too
  --header N:S:ROW          header of file N, sheet S is sheet row ROW (all 1-based)

column options (names as `plan` shows them):
  --join A=B                put column B into column A
  --join-suggested          join every suggested pair (연락처 = 전화번호, ...)
  --drop NAME               leave column NAME out
  --rename OLD=NEW

write options:
  --to xlsx|excel-csv|legacy-csv   (default xlsx)
        xlsx        values kept as they were (leading zeros, long numbers);
                    rows left out listed on a second sheet
        excel-csv   UTF-8 with BOM, CRLF
        legacy-csv  CP949, CRLF; characters it cannot hold are replaced
  --source-col NAME         name of the source column (default 출처)
  --no-source               no source column
  --dedupe                  leave out rows equal to an earlier row
  --keep-blank              keep blank rows
  --keep-totals             keep total rows (합계, 소계, ...)
  --tsv                     print the merged table as tab-separated text
  --json                    print the summary as one JSON line for the run:
                            input (the FILEs), ok, findings (unreadable files)

  --opts JSON               options as the web page sends them (replaces the above)
  -h, --help                print this help
  -V, --version             print the version

exit status: 0 merged, 1 merged but some files could not be read, 2 usage or I/O error";

#[derive(Default)]
struct Args {
    cmd: String,
    files: Vec<String>,
    po: PlanOptions,
    header_rows: Vec<(usize, usize, usize)>,
    joins: Vec<(String, String)>,
    join_suggested: bool,
    drops: Vec<String>,
    renames: Vec<(String, String)>,
    ms: MergeSettings,
    target: Target,
    out: Option<String>,
    tsv: bool,
    json: bool,
    opts: Option<String>,
}

fn split_pair(v: &str, flag: &str) -> Result<(String, String), String> {
    v.split_once('=').map(|(a, b)| (String::from(a), String::from(b))).ok_or(format!("{flag} needs A=B, not {v:?}"))
}

fn parse_args(mut it: impl Iterator<Item = String>) -> Result<Args, String> {
    let cmd = it.next().ok_or("give a command: plan or merge")?;
    if cmd != "plan" && cmd != "merge" {
        return Err(format!("unknown command {cmd:?}"));
    }
    let mut a = Args { cmd, ..Args::default() };
    while let Some(arg) = it.next() {
        let mut val = |name: &str| it.next().ok_or(format!("{name} needs a value"));
        match arg.as_str() {
            "--sheets" => {
                let v = val("--sheets")?;
                a.po.sheets = SheetMode::from_code(&v).ok_or(format!("--sheets first, all or same, not {v:?}"))?;
            }
            "--sheet-name" => a.po.same_name = Some(val("--sheet-name")?),
            "--hidden" => a.po.include_hidden = true,
            "--header" => {
                let v = val("--header")?;
                let n: Vec<usize> = v.split(':').filter_map(|x| x.parse().ok()).collect();
                if n.len() != 3 || n.contains(&0) {
                    return Err(format!("--header N:S:ROW (1-based), not {v:?}"));
                }
                a.header_rows.push((n[0] - 1, n[1] - 1, n[2] - 1));
            }
            "--join" => a.joins.push(split_pair(&val("--join")?, "--join")?),
            "--join-suggested" => a.join_suggested = true,
            "--drop" => a.drops.push(val("--drop")?),
            "--rename" => a.renames.push(split_pair(&val("--rename")?, "--rename")?),
            "--to" => {
                let v = val("--to")?;
                a.target = Target::from_code(&v).ok_or(format!("unknown target {v:?}"))?;
            }
            "--source-col" => a.ms.source_col = Some(val("--source-col")?),
            "--no-source" => a.ms.source_col = None,
            "--dedupe" => a.ms.dedupe = true,
            "--keep-blank" => a.ms.skip_blank_rows = false,
            "--keep-totals" => a.ms.skip_total_rows = false,
            "--tsv" => a.tsv = true,
            "--json" => a.json = true,
            "--opts" => a.opts = Some(val("--opts")?),
            "-o" | "--output" => a.out = Some(val("-o")?),
            "-h" | "--help" => return Err(String::new()),
            s if s.starts_with('-') && s != "-" => return Err(format!("unknown option {s:?}")),
            _ => a.files.push(arg),
        }
    }
    if a.files.is_empty() {
        return Err(String::from("give at least one FILE"));
    }
    a.po.header_rows = a.header_rows.iter().map(|&(b, s, r)| ((b, s), r)).collect();
    Ok(a)
}

/// The union column called `name`: exact first, then by header key.
fn column(union: &[String], name: &str) -> Result<usize, String> {
    union
        .iter()
        .position(|u| u == name)
        .or_else(|| union.iter().position(|u| header_key(u) == header_key(name)))
        .ok_or(format!("no column {name:?}; columns: {}", union.join(", ")))
}

fn run(a: Args) -> Result<u8, String> {
    let mut inputs: Vec<(String, Vec<u8>)> = Vec::new();
    for f in &a.files {
        let b = std::fs::read(f).map_err(|e| format!("{f}: {e}"))?;
        inputs.push((f.rsplit(['/', '\\']).next().unwrap_or(f).to_string(), b));
    }
    let list: Vec<(&str, &[u8])> = inputs.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
    let books = read_all(&list);
    let unreadable = books.iter().filter(|b| b.kind == Kind::Unreadable).count();
    for b in books.iter().filter(|b| b.kind == Kind::Unreadable) {
        eprintln!("sheetmerge: {}: {}", b.name, b.problem.as_ref().map_or("", |p| p.message.as_str()));
    }
    let status = u8::from(unreadable > 0);
    if let Some(o) = &a.opts {
        return run_opts(&a, &books, o).map(|()| status);
    }
    let p = plan(&books, &a.po);
    if a.cmd == "plan" {
        if a.json {
            println!("{}", run_line(&a.files, &books, &report::plan_json(&books, &p)));
        } else {
            print_plan(&books, &p);
        }
        return Ok(status);
    }
    if p.picks.is_empty() {
        return Err(String::from("합칠 표가 없어요"));
    }
    let union = &p.alignment.union;
    let mut e = Edits::default();
    if a.join_suggested {
        e.joins.extend(p.suggestions.iter().map(|s| (s.keep, s.other)));
    }
    for (k, o) in &a.joins {
        e.joins.push((column(union, k)?, column(union, o)?));
    }
    for d in &a.drops {
        e.drops.push(column(union, d)?);
    }
    for (o, n) in &a.renames {
        e.renames.push((column(union, o)?, n.clone()));
    }
    let m = merge(p, &e, &a.ms)?;
    let o = write(&m, a.target);
    if a.tsv {
        let t = &m.result.table;
        for r in std::iter::once(&t.header).chain(&t.rows) {
            println!("{}", r.iter().map(|c| c.replace(['\t', '\n', '\r'], " ")).collect::<Vec<_>>().join("\t"));
        }
    } else if a.json {
        println!("{}", run_line(&a.files, &books, &report::merge_json(&m, &o, 50)));
    } else {
        let r = &m.result;
        eprintln!(
            "sheetmerge: 표 {}개, {}행 → {}행 (중복 {}, 빈 줄·합계 줄 {})",
            m.plan.picks.len(),
            commas(m.input_rows),
            commas(r.table.rows.len()),
            commas(r.duplicates.len()),
            commas(r.skipped.len())
        );
    }
    save(&a, &o.filename, &o.bytes, a.tsv || a.json)?;
    Ok(status)
}

/// The `--json` line of a run: one object for all FILEs (they are merged into one
/// table), `input` is the list of FILEs, files that could not be read are findings.
fn run_line(files: &[String], books: &[Book], report: &str) -> String {
    let found: Vec<String> = books
        .iter()
        .filter(|b| b.kind == Kind::Unreadable)
        .map(|b| {
            let why = b.problem.as_ref().map_or("", |p| p.message.as_str());
            let file = format!("\"file\":{}", cli::json_str(&b.name));
            cli::finding_with("sheetmerge/unreadable", "high", &format!("{}: {why}", b.name), &file)
        })
        .collect();
    cli::json_line_all(files, found.is_empty(), &found, report)
}

fn save(a: &Args, default_name: &str, bytes: &[u8], printed: bool) -> Result<(), String> {
    match a.out.as_deref() {
        Some("-") => {
            use std::io::Write;
            std::io::stdout().write_all(bytes).map_err(|e| e.to_string())
        }
        Some(path) => std::fs::write(path, bytes).map_err(|e| format!("{path}: {e}")),
        None if printed => Ok(()),
        None => {
            std::fs::write(default_name, bytes).map_err(|e| format!("{default_name}: {e}"))?;
            eprintln!("sheetmerge: {default_name}");
            Ok(())
        }
    }
}

/// `--opts`: the same JSON options and output as the page.
fn run_opts(a: &Args, books: &[Book], o: &str) -> Result<(), String> {
    if json::parse(o).is_none() {
        return Err(String::from("--opts is not JSON"));
    }
    if a.cmd == "plan" {
        println!("{}", wasm::load_json(books, o));
        return Ok(());
    }
    let (meta, bytes) = wasm::merge_json(books, o)?;
    if a.json {
        println!("{meta}");
    }
    let name = json::parse(&meta).and_then(|j| j.get("filename").and_then(Json::as_str).map(String::from));
    save(a, name.as_deref().unwrap_or("합친 표.xlsx"), &bytes, a.json)
}

fn print_plan(books: &[Book], p: &sheetmerge::Plan) {
    for b in books {
        match &b.problem {
            Some(pr) => println!("✗ {}: {}", b.name, pr.message),
            None => {
                let enc = b.encoding.map(|e| format!(" ({e})")).unwrap_or_default();
                println!("· {}{enc}: 시트 {}개", b.name, b.sheets.len());
            }
        }
    }
    println!();
    println!("합칠 표 {}개:", p.picks.len());
    for (k, t) in p.picks.iter().zip(&p.tables) {
        println!("  {} — 머리글 {}행, {}행 × {}열", k.label, k.header_row + 1, t.rows.len(), t.header.len());
    }
    println!();
    println!("열 {}개:", p.alignment.union.len());
    for (u, name) in p.alignment.union.iter().enumerate() {
        let n = p.alignment.map.iter().filter(|m| m[u].is_some()).count();
        let fuzzy: Vec<String> = p
            .alignment
            .fuzzy
            .iter()
            .filter(|f| f.union == u)
            .map(|f| format!("{} ← {}", f.b, p.picks[f.table].label))
            .collect();
        let extra =
            if fuzzy.is_empty() { String::new() } else { format!("  [비슷한 이름: {}]", fuzzy.join(", ")) };
        println!("  {:>2}. {}  (표 {n}개){extra}", u + 1, if name.is_empty() { "(이름 없음)" } else { name });
    }
    if !p.suggestions.is_empty() {
        println!();
        println!("같은 열일 수 있어요 (--join A=B 또는 --join-suggested):");
        for s in &p.suggestions {
            println!("  {} = {}", p.alignment.union[s.keep], p.alignment.union[s.other]);
        }
    }
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    match parse_args(std::env::args().skip(1)) {
        Err(e) if e.is_empty() => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("sheetmerge: {e}\n\n{USAGE}");
            ExitCode::from(2)
        }
        Ok(a) => match run(a) {
            Ok(s) => ExitCode::from(s),
            Err(e) => {
                eprintln!("sheetmerge: {e}");
                ExitCode::from(2)
            }
        },
    }
}
