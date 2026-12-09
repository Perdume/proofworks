//! `kpii` command line: find, mask and restore Korean personal data.
use std::io::{Read, Write};
use std::process::ExitCode;

use kpii::{Confidence, Kind, KindSet, Options, Style, Table};

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
kpii - find, mask and restore Korean personal data

usage:
  kpii scan    [--csv] [--kinds LIST] [--min low|medium|high] [FILE]
  kpii mask    [--csv] [--kinds LIST] [--min LEVEL] [--style partial|full|token] [--table OUT] [FILE]
  kpii restore --table TABLE [FILE]

Reads FILE or standard input (UTF-8). LIST is comma-separated kind ids
(rrn,frn,phone,email,card,account,bizno,passport,license,plate,ip,address,name),
`all`, or `default` (all but bizno). `scan` prints one finding per line:
start, end, kind, confidence, reason, text (tab-separated). `mask --style token`
needs --table: the pseudonym table is written there (keep it private).

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 done, 2 usage or I/O error";

fn this_year() -> u16 {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    // days since 1970-01-01 -> civil year (Hinnant)
    let z = (secs / 86400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64) as u16
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        eprintln!("{USAGE}");
        std::process::exit(cli::EXIT_USAGE);
    };
    if !matches!(cmd, "scan" | "mask" | "restore") {
        cli::usage_error(format_args!("unknown command '{cmd}'"));
    }
    let mut opts = Options { latest_birth_year: this_year(), ..Options::default() };
    let mut csv = false;
    let mut style = Style::Partial;
    let mut table_path: Option<String> = None;
    let mut file: Option<String> = None;
    let mut i = 1;
    while i < args.len() {
        let a = args[i].as_str();
        let mut val = || -> Result<String, String> {
            i += 1;
            args.get(i).cloned().ok_or_else(|| format!("{a} needs a value"))
        };
        match a {
            "--csv" => csv = true,
            "--kinds" => {
                let v = val()?;
                opts.kinds = match v.as_str() {
                    "all" => KindSet::all(),
                    "default" => KindSet::default_set(),
                    _ => {
                        let mut s = KindSet::EMPTY;
                        for k in v.split(',') {
                            s = s.with(Kind::from_id(k.trim()).ok_or_else(|| format!("unknown kind {k}"))?);
                        }
                        s
                    }
                }
            }
            "--min" => opts.min_confidence = Confidence::from_id(&val()?).ok_or("bad --min")?,
            "--style" => style = Style::from_id(&val()?).ok_or("bad --style")?,
            "--table" => table_path = Some(val()?),
            "--year" => opts.latest_birth_year = val()?.parse().map_err(|_| "bad --year")?,
            _ if a.starts_with('-') && a != "-" => return Err(format!("unknown option {a}\n{USAGE}")),
            _ => file = Some(a.to_string()),
        }
        i += 1;
    }
    let mut raw = Vec::new();
    match &file {
        Some(f) if f != "-" => raw = std::fs::read(f).map_err(|e| format!("{f}: {e}"))?,
        _ => {
            cli::stdin_or_usage(USAGE);
            std::io::stdin().read_to_end(&mut raw).map_err(|e| e.to_string())?;
        }
    }
    let text = String::from_utf8(raw).map_err(|_| "input is not UTF-8 (convert CP949 files first)".to_string())?;
    let find = |t: &str| if csv { kpii::scan_csv(t, &opts).1 } else { kpii::scan(t, &opts) };
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    match cmd {
        "scan" => {
            for f in find(&text) {
                let shown: String = text[f.start..f.end].chars().map(|c| if c == '\t' || c == '\n' { ' ' } else { c }).collect();
                writeln!(out, "{}\t{}\t{}\t{}\t{}\t{}", f.start, f.end, f.kind.id(), f.confidence.id(), f.reason.code(), shown)
                    .map_err(|e| e.to_string())?;
            }
        }
        "mask" => {
            if style == Style::Token && table_path.is_none() {
                return Err("mask --style token needs --table OUT".into());
            }
            let m = kpii::mask(&text, &find(&text), style);
            out.write_all(m.text.as_bytes()).map_err(|e| e.to_string())?;
            if let Some(p) = table_path {
                std::fs::write(&p, m.table.to_text()).map_err(|e| format!("{p}: {e}"))?;
            }
        }
        "restore" => {
            let p = table_path.ok_or("restore needs --table TABLE")?;
            let t = std::fs::read_to_string(&p).map_err(|e| format!("{p}: {e}"))?;
            let table = Table::from_text(&t).map_err(|e| format!("{p}: {e}"))?;
            let r = kpii::restore(&text, &table);
            out.write_all(r.text.as_bytes()).map_err(|e| e.to_string())?;
            if !r.unknown.is_empty() {
                eprintln!("kpii: {} token(s) not in the table were left as they are", r.unknown.len());
            }
        }
        _ => return Err(USAGE.into()),
    }
    out.flush().map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("kpii: {e}");
            ExitCode::from(2)
        }
    }
}
