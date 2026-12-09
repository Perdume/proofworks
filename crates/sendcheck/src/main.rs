//! `sendcheck` command line: check an Excel file before sending it, and make a copy.
use std::process::ExitCode;

use sendcheck::{ACTIONS, Settings, action_caution, action_label, json, opts};

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
sendcheck - hidden places and Korean personal data in an Excel file, before you send it

usage:
  sendcheck check FILE.xlsx [--json [--texts]] [--year Y] [--min low|medium|high] [--kinds LIST]
  sendcheck copy  FILE.xlsx OUT.xlsx [--remove recommended|all|none|LIST] [--keep LIST]
                  [--mask hidden|all|off] [--style partial|full] [--json] [--year Y] [--min L] [--kinds LIST]
  sendcheck actions

check: lists every hidden place in the workbook and the Korean personal data in it.
  Exit 0 nothing hidden, 1 hidden places found, 2 the file could not be read.
copy: writes a copy without the hidden places (`sendcheck actions` lists them; the
  recommended set leaves out the two that can change visible values) and with the
  personal data left in hidden places masked (`홍*동`), then checks the copy again.
  Exit 0 when the copy has nothing left that was asked for, 1 otherwise.

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 nothing found / nothing left, 1 hidden places found / left,
2 usage error or a file that could not be read";

fn this_year() -> u16 {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let z = (secs / 86400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64) as u16
}

struct Args {
    files: Vec<String>,
    query: Vec<String>,
    json: bool,
    texts: bool,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut a =
        Args { files: Vec::new(), query: vec![std::format!("year={}", this_year())], json: false, texts: false };
    let mut it = args.iter();
    while let Some(x) = it.next() {
        match x.as_str() {
            "--json" => a.json = true,
            "--texts" => a.texts = true,
            "--remove" | "--keep" | "--mask" | "--style" | "--year" | "--min" | "--kinds" => {
                let v = it.next().ok_or_else(|| std::format!("{x} needs a value"))?;
                a.query.push(std::format!("{}={}", &x[2..], v.replace('%', "%25").replace('&', "%26")));
            }
            s if s.starts_with("--") => return Err(std::format!("unknown option {s}")),
            _ => a.files.push(x.clone()),
        }
    }
    Ok(a)
}

/// The page's JSON without its leading `"ok"` (whether the file could be
/// read at all): on the command line `ok` means what the exit status means
/// (CLI.md), and a refusal is told by its `error` field.
fn without_ok(j: String) -> String {
    match j.strip_prefix("{\"ok\":true,").or_else(|| j.strip_prefix("{\"ok\":false,")) {
        Some(rest) => format!("{{{rest}"),
        None => j,
    }
}

fn read(path: &str) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| std::format!("{path}: {e}"))
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    let Some(cmd) = args.first() else {
        return Err(USAGE.into());
    };
    match cmd.as_str() {
        "-h" | "--help" | "help" => {
            println!("{USAGE}");
            Ok(ExitCode::SUCCESS)
        }
        "-V" | "--version" => {
            println!("sendcheck {}", env!("CARGO_PKG_VERSION"));
            Ok(ExitCode::SUCCESS)
        }
        "actions" => {
            let rec = sendcheck::CopyOptions::recommended().remove;
            for a in ACTIONS {
                let mark = if rec.covers(a) { "recommended" } else { "on request" };
                print!("{:<24} {:<12} {}", a.id(), mark, action_label(a));
                if let Some(c) = action_caution(a) {
                    print!(" ({c})");
                }
                println!();
            }
            Ok(ExitCode::SUCCESS)
        }
        "check" => {
            let a = parse(&args[1..])?;
            let [file] = a.files.as_slice() else {
                return Err(USAGE.into());
            };
            let o = opts::parse(&a.query.join("&"))?;
            let s = Settings { pii: o.settings.pii, ..Settings::default() };
            let bytes = read(file)?;
            match sendcheck::check(&bytes, &s) {
                Ok(c) => {
                    if a.json {
                        // One line (CLI.md): every hidden place with content is a finding.
                        let found: Vec<String> = c
                            .report
                            .hidden_findings()
                            .map(|f| {
                                let base = cli::finding_json(&format!("sendcheck/{}", f.place.id()), "high", &f.summary);
                                format!("{},\"count\":{}}}", &base[..base.len() - 1], f.count)
                            })
                            .collect();
                        let report = without_ok(json::check_with(&c, a.texts));
                        println!("{}", cli::json_line(file, c.summary.hidden_places == 0, &found, &report));
                    } else {
                        let name = std::path::Path::new(file)
                            .file_name()
                            .map_or(file.clone(), |n| n.to_string_lossy().into_owned());
                        print!("{}", json::text(&c, &name));
                    }
                    Ok(if c.summary.hidden_places > 0 { ExitCode::from(1) } else { ExitCode::SUCCESS })
                }
                Err(r) => {
                    if a.json {
                        println!("{}", cli::json_line(file, false, &[], &without_ok(json::refusal(&r))));
                    } else {
                        eprintln!("{file}: {}", r.message_ko());
                    }
                    Ok(ExitCode::from(2))
                }
            }
        }
        "copy" => {
            let a = parse(&args[1..])?;
            let [file, out] = a.files.as_slice() else {
                return Err(USAGE.into());
            };
            let o = opts::parse(&a.query.join("&"))?;
            let bytes = read(file)?;
            match sendcheck::copy(&bytes, &o) {
                Ok(c) => {
                    std::fs::write(out, &c.bytes).map_err(|e| std::format!("{out}: {e}"))?;
                    if a.json {
                        let found: Vec<String> = c
                            .left
                            .iter()
                            .map(|l| cli::finding_json("sendcheck/left-in-copy", "high", l))
                            .chain(c.problems.iter().map(|p| cli::finding_json("sendcheck/copy-problem", "high", p)))
                            .collect();
                        let ok = c.left.is_empty() && c.problems.is_empty();
                        println!("{}", cli::json_line(file, ok, &found, &without_ok(json::copy(&c))));
                    } else {
                        for d in &c.done {
                            println!("{d}");
                        }
                        for w in &c.warnings {
                            println!("주의: {w}");
                        }
                        for l in &c.left {
                            println!("남음: {l}");
                        }
                        for p in &c.problems {
                            println!("문제: {p}");
                        }
                        println!("{out}: {}", json::headline(&c.after));
                    }
                    let ok = c.left.is_empty() && c.problems.is_empty();
                    Ok(if ok { ExitCode::SUCCESS } else { ExitCode::from(1) })
                }
                Err(r) => {
                    if a.json {
                        println!("{}", cli::json_line(file, false, &[], &without_ok(json::refusal(&r))));
                    } else {
                        eprintln!("{file}: {}", r.message_ko());
                    }
                    Ok(ExitCode::from(2))
                }
            }
        }
        other => Err(std::format!("unknown command `{other}`\n{USAGE}")),
    }
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("sendcheck: {e}");
            ExitCode::from(2)
        }
    }
}
