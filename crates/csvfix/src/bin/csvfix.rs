//! `csvfix`: check what Excel would do to a CSV file, and write a version that opens intact.

use std::process::ExitCode;

use csvfix::{Encoding, Fallback, FileOptions, Level, Settings, Target, analyze, commas, convert, load};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
csvfix: open CSV files in Excel without breaking them

usage:
  csvfix check [READ OPTIONS] [--to TARGET] [--json] FILE...
      What Excel does to each file when it is opened by double-click: broken
      Korean, lost leading zeros, numbers past 15 digits, dates, formulas, ...
      (in Korean; --json for the full report the web page uses).
  csvfix convert [READ OPTIONS] [WRITE OPTIONS] [-o OUT] FILE...
      Write FILE as TARGET. Several files become one workbook with a sheet
      each, or a ZIP of CSV files. OUT defaults to a name next to the first FILE.

read options (default: detect):
  --encoding utf-8|cp949|utf-16le|utf-16be|mixed
  --delimiter ,|tab|;|pipe
  --header yes|no
  --text-cols A,C,...   columns kept as text in the .xlsx (default: automatic)

write options:
  --to xlsx|excel-csv|legacy-csv|web-csv   (default xlsx)
        xlsx        every value kept as written; numbers that survive stay numbers
        excel-csv   UTF-8 with BOM, CRLF: Excel shows Korean correctly
        legacy-csv  CP949, CRLF: for old Korean programs; replaced characters listed
        web-csv     UTF-8 without BOM, LF
  --formula-guard       CSV: put ' before values Excel would run as formulas
  --trim                remove spaces around values
  --no-nfc              keep decomposed (Mac) Hangul as is
  --fallback similar|question|drop|ncr   legacy-csv: unmappable characters

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 nothing breaks, 1 Excel would change or garble something (check)
or characters were replaced (convert to legacy-csv), 2 usage or I/O error";

struct Args {
    cmd: String,
    files: Vec<String>,
    fo: FileOptions,
    st: Settings,
    json: bool,
    out: Option<String>,
}

fn parse_args(mut it: impl Iterator<Item = String>) -> Result<Args, String> {
    let cmd = it.next().ok_or("give a command: check or convert")?;
    if cmd != "check" && cmd != "convert" {
        return Err(format!("unknown command {cmd:?}"));
    }
    let mut a =
        Args { cmd, files: Vec::new(), fo: FileOptions::default(), st: Settings::default(), json: false, out: None };
    while let Some(arg) = it.next() {
        let mut val = |name: &str| it.next().ok_or(format!("{name} needs a value"));
        match arg.as_str() {
            "--encoding" => {
                let v = val("--encoding")?;
                a.fo.encoding = Some(Encoding::from_name(&v).ok_or(format!("unknown encoding {v:?}"))?);
            }
            "--delimiter" => {
                a.fo.delimiter = Some(match val("--delimiter")?.as_str() {
                    "," | "comma" => b',',
                    "tab" | "\t" => b'\t',
                    ";" | "semicolon" => b';',
                    "|" | "pipe" => b'|',
                    v => return Err(format!("unknown delimiter {v:?}")),
                });
            }
            "--header" => {
                a.fo.header = Some(match val("--header")?.as_str() {
                    "yes" | "true" | "1" => true,
                    "no" | "false" | "0" => false,
                    v => return Err(format!("--header yes or no, not {v:?}")),
                });
            }
            "--text-cols" => {
                let v = val("--text-cols")?;
                let mut cols = Vec::new();
                for p in v.split(',').filter(|p| !p.is_empty()) {
                    cols.push(ooxml::col_index(&p.to_ascii_uppercase()).ok_or(format!("not a column: {p:?}"))?);
                }
                a.fo.text_columns = Some(cols);
            }
            "--to" => {
                let v = val("--to")?;
                a.st.target = Target::from_code(&v).ok_or(format!("unknown target {v:?}"))?;
            }
            "--fallback" => {
                a.st.fallback = match val("--fallback")?.as_str() {
                    "similar" => Fallback::Similar,
                    "question" => Fallback::Question,
                    "drop" => Fallback::Drop,
                    "ncr" => Fallback::NumericRef,
                    v => return Err(format!("unknown fallback {v:?}")),
                };
            }
            "--formula-guard" => a.st.formula_guard = true,
            "--trim" => a.st.trim = true,
            "--no-nfc" => a.st.nfc = false,
            "--json" => a.json = true,
            "-o" => a.out = Some(val("-o")?),
            s if s.starts_with('-') && s != "-" => return Err(format!("unknown option {s}")),
            _ => a.files.push(arg),
        }
    }
    if a.files.is_empty() {
        return Err(format!("{}: give at least one FILE", a.cmd));
    }
    Ok(a)
}

fn read(path: &str) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("{path}: {e}"))
}

fn check(a: &Args) -> Result<u8, String> {
    let mut status = 0;
    for f in &a.files {
        let bytes = read(f)?;
        let l = load(f, &bytes, &a.fo);
        let an = analyze(&l, &Settings { preview_rows: if a.json { a.st.preview_rows } else { 0 }, ..a.st.clone() });
        let bad = an.facts.iter().any(|x| x.level == Level::Bad);
        if bad {
            status = 1;
        }
        if a.json {
            let findings: Vec<String> = an
                .facts
                .iter()
                .map(|x| {
                    let severity = match x.level {
                        Level::Bad => "high",
                        Level::Warn => "medium",
                        Level::Info => "low",
                    };
                    cli::finding_json(&format!("csvfix/{}", x.code), severity, &x.text)
                })
                .collect();
            println!("{}", cli::json_line(f, !bad, &findings, &an.to_json(&l)));
            continue;
        }
        println!("{f}");
        println!(
            "  {} · {} · {}행 × {}열 · 머리글 {}",
            l.encoding.name(),
            csvfix::csv::delimiter_name(l.delimiter),
            commas(an.rows),
            an.max_width,
            if l.header { "있음" } else { "없음" }
        );
        println!("  {}", an.headline);
        for x in &an.facts {
            let mark = match x.level {
                Level::Bad => "!",
                Level::Warn => "~",
                Level::Info => "-",
            };
            match &x.example {
                Some(e) => println!("  {mark} {} [예: {e}]", x.text),
                None => println!("  {mark} {}", x.text),
            }
        }
        let text: Vec<String> = an.columns.iter().filter(|c| c.text).map(|c| c.label()).collect();
        if !text.is_empty() {
            println!("  엑셀 파일로 받으면 글자로 지키는 열: {}", text.join(", "));
        }
    }
    Ok(status)
}

fn run(a: &Args) -> Result<u8, String> {
    if a.cmd == "check" {
        return check(a);
    }
    let data: Vec<Vec<u8>> = a.files.iter().map(|f| read(f)).collect::<Result<_, _>>()?;
    let list: Vec<(&str, &[u8], FileOptions)> =
        a.files.iter().zip(&data).map(|(n, b)| (n.as_str(), b.as_slice(), a.fo.clone())).collect();
    let o = convert(&list, &a.st);
    let out = match &a.out {
        Some(p) => std::path::PathBuf::from(p),
        None => std::path::Path::new(&a.files[0]).with_file_name(&o.filename),
    };
    std::fs::write(&out, &o.bytes).map_err(|e| format!("{}: {e}", out.display()))?;
    eprintln!("wrote {} ({} bytes)", out.display(), commas(o.bytes.len()));
    if let Some(r) = &o.xlsx_report {
        for (i, cols) in o.text_columns.iter().enumerate() {
            let names: Vec<String> = cols.iter().map(|&c| ooxml::col_name(c)).collect();
            if !names.is_empty() {
                eprintln!("  {}: text columns {}", a.files[i], names.join(","));
            }
        }
        eprintln!("  {} cells written as numbers", commas(o.numbers));
        if !r.is_clean() {
            eprintln!(
                "  Excel limits: {} cells cut at 32,767 characters, {} cells past column XFD dropped, {} sheets split",
                r.truncated_cells.len(),
                r.dropped_cells.iter().map(|d| d.1).sum::<usize>(),
                r.split_sheets.len()
            );
        }
    }
    if o.guarded + o.trimmed + o.composed > 0 {
        eprintln!("  formula guard {}, trimmed {}, Hangul composed {}", o.guarded, o.trimmed, o.composed);
    }
    for r in o.replaced.iter().take(50) {
        eprintln!("  {}!{}{}: {:?} -> {:?}", a.files[r.file], ooxml::col_name(r.col), r.row, r.text, r.replacement);
    }
    if o.replaced.len() > 50 {
        eprintln!("  ... {} more replaced", o.replaced.len() - 50);
    }
    Ok(u8::from(!o.replaced.is_empty()))
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    match parse_args(args.into_iter()).and_then(|a| run(&a)) {
        Ok(s) => ExitCode::from(s),
        Err(e) => {
            eprintln!("csvfix: {e}");
            ExitCode::from(2)
        }
    }
}
