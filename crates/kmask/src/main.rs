//! `kmask`: mask Korean personal data in a text or CSV file, and put it back.
use std::process::ExitCode;

use kmask::json::Json;

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "kmask - 개인정보 가리개: mask Korean personal data in a text or CSV file, and put it back

usage:
  kmask [mask] FILE [--style token|partial|full] [-o OUT] [--table TABLE] [--kinds LIST] [--suggested]
  kmask restore FILE --table TABLE [-o OUT]
  kmask scan FILE [--json]

FILE is a text or CSV/TSV file in UTF-8, CP949 (옛 한글) or UTF-16 (`-` for
standard input); output is UTF-8 (with a BOM when the input had one or was CP949,
so Excel opens it). Tables (.csv,
.tsv, or text whose first row names personal-data columns) are read by column.
mask writes OUT (default: standard output); with --style token (the default) it
also writes the pseudonym table TABLE (default: OUT.kmask-table.txt), which
restore needs; an existing TABLE is continued (its values keep their
pseudonyms). Keep the table private: it undoes the masking.
--suggested also masks low-confidence findings (the app shows them unchecked).
--kinds: comma-separated ids (rrn,frn,phone,email,card,account,bizno,passport,
license,plate,ip,address,name); default: all but bizno.

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 done (scan: nothing found), 1 scan found personal data,
2 usage or I/O error";

fn this_year() -> usize {
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    (1970.0 + s as f64 / 31_556_952.0) as usize
}

fn run() -> Result<(), String> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("{USAGE}");
        std::process::exit(cli::EXIT_USAGE);
    }
    let cmd = match args[0].as_str() {
        "mask" | "restore" | "scan" => args.remove(0),
        _ => "mask".to_string(),
    };
    let (mut file, mut out, mut table, mut style, mut json, mut suggested) = (None, None, None, "token".to_string(), false, false);
    let mut kinds: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].clone();
        let mut val = || {
            i += 1;
            args.get(i).cloned().ok_or(format!("{a} needs a value"))
        };
        match a.as_str() {
            "-o" | "--out" => out = Some(val()?),
            "--table" => table = Some(val()?),
            "--style" => style = val()?,
            "--kinds" => kinds = Some(val()?),
            "--json" => json = true,
            "--suggested" => suggested = true,
            s if s.starts_with('-') && s != "-" => return Err(format!("unknown option {s}\n\n{USAGE}")),
            _ => file = Some(a.clone()),
        }
        i += 1;
    }
    let file = file.ok_or(USAGE)?;
    let input = if file == "-" {
        let mut v = Vec::new();
        std::io::Read::read_to_end(&mut std::io::stdin(), &mut v).map_err(|e| e.to_string())?;
        v
    } else {
        std::fs::read(&file).map_err(|e| format!("{file}: {e}"))?
    };
    let lower = file.to_ascii_lowercase();
    let table_flag = if lower.ends_with(".csv") || lower.ends_with(".tsv") { "true" } else { "null" };
    let kinds_json = match &kinds {
        Some(k) => format!("[{}]", k.split(',').map(|x| format!("\"{}\"", x.trim())).collect::<Vec<_>>().join(",")),
        None => "[\"rrn\",\"frn\",\"phone\",\"email\",\"card\",\"account\",\"passport\",\"license\",\"plate\",\"ip\",\"address\",\"name\"]".into(),
    };
    let scan_opts = format!("{{\"table\":{table_flag},\"kinds\":{kinds_json},\"year\":{},\"min\":\"low\"}}", this_year());
    let scanned = kmask::run("scan", &input, scan_opts.as_bytes());
    let meta = kmask::json::parse(&scanned.meta).map_err(|e| e.to_string())?;
    if let Some(e) = meta.get("message").and_then(Json::as_str) {
        return Err(e.to_string());
    }
    if let Some(enc) = meta.get("encoding").and_then(Json::as_str).filter(|e| !matches!(*e, "utf-8" | "ascii")) {
        eprintln!("kmask: {file}: {enc}로 읽었어요 (읽지 못한 글자 {}개)", meta.get("errors").and_then(Json::as_usize).unwrap_or(0));
    }
    let findings: Vec<&Json> = meta
        .get("findings")
        .and_then(Json::as_arr)
        .unwrap_or(&[])
        .iter()
        .filter(|f| suggested || f.as_arr().and_then(|a| a.get(3)).and_then(Json::as_str) != Some("low"))
        .collect();
    let text = String::from_utf8_lossy(&scanned.data).into_owned();
    match cmd.as_str() {
        "scan" => {
            use std::io::Write;
            let mut w = std::io::BufWriter::new(std::io::stdout().lock());
            if json {
                // One line for the file (CLI.md); a finding's severity is its confidence.
                let fs: Vec<String> = findings
                    .iter()
                    .map(|f| {
                        let a = f.as_arr().unwrap();
                        let (s, e) = (a[0].as_usize().unwrap(), a[1].as_usize().unwrap());
                        let (k, conf, why) = (a[2].as_str().unwrap(), a[3].as_str().unwrap(), a[4].as_str().unwrap());
                        let label = meta.get("labels").and_then(|l| l.get(k)).and_then(Json::as_str).unwrap_or(k);
                        let reason = meta.get("reasons").and_then(|r| r.get(why)).and_then(Json::as_str).unwrap_or("");
                        let message = if reason.is_empty() { label.to_string() } else { format!("{label}: {reason}") };
                        let base = cli::finding_json(&format!("kmask/{k}"), conf, &message);
                        format!(
                            "{},\"start\":{s},\"end\":{e},\"kind\":{},\"confidence\":{},\"reason\":{}}}",
                            &base[..base.len() - 1],
                            cli::json_str(k),
                            cli::json_str(conf),
                            cli::json_str(why)
                        )
                    })
                    .collect();
                let _ = writeln!(w, "{}", cli::json_line(&file, fs.is_empty(), &fs, "{}"));
            }
            for f in findings.iter().filter(|_| !json) {
                let a = f.as_arr().unwrap();
                let (s, e) = (a[0].as_usize().unwrap(), a[1].as_usize().unwrap());
                let k = a[2].as_str().unwrap();
                let r = {
                    let label = meta.get("labels").and_then(|l| l.get(k)).and_then(Json::as_str).unwrap_or(k);
                    let reason = meta.get("reasons").and_then(|r| r.get(a[4].as_str().unwrap())).and_then(Json::as_str).unwrap_or("");
                    writeln!(w, "{label}\t{}\t{}\t{reason}", a[3].as_str().unwrap(), text[s..e].replace(['\n', '\t'], " "))
                };
                if r.is_err() {
                    return Ok(()); // reader went away (`| head`)
                }
            }
            let _ = w.flush();
            if !findings.is_empty() {
                std::process::exit(cli::EXIT_FAIL);
            }
            Ok(())
        }
        "mask" => {
            let mut fj = String::from("[");
            for (k, f) in findings.iter().enumerate() {
                let a = f.as_arr().unwrap();
                if k > 0 {
                    fj.push(',');
                }
                fj.push_str(&format!("[{},{},\"{}\",{}]", a[0].as_usize().unwrap(), a[1].as_usize().unwrap(), a[2].as_str().unwrap(), a[5].as_usize().unwrap_or(0)));
            }
            fj.push(']');
            // token style: an existing table file is continued, so earlier
            // pseudonyms keep their values and the file restores both texts
            let table_path = if style == "token" {
                Some(table.or(out.as_ref().map(|o| format!("{o}.kmask-table.txt"))).ok_or("--style token needs --table TABLE or -o OUT")?)
            } else {
                None
            };
            let base = match &table_path {
                Some(p) if std::path::Path::new(p).exists() => std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"))?,
                _ => String::new(),
            };
            let mut opts = format!("{{\"style\":\"{style}\",\"findings\":{fj},\"base\":");
            kmask::json::push_str(&mut opts, &base);
            opts.push('}');
            let m = kmask::run("mask", text.as_bytes(), opts.as_bytes());
            let mm = kmask::json::parse(&m.meta).map_err(|e| e.to_string())?;
            if let Some(e) = mm.get("message").and_then(Json::as_str) {
                return Err(match &table_path {
                    Some(p) if mm.get("error").and_then(Json::as_str) == Some("base") => format!("{p}: 대응표 파일이 아니에요 ({e})"),
                    _ => e.to_string(),
                });
            }
            let mut body = Vec::new();
            // a BOM keeps Excel from reading UTF-8 as the old encoding
            let enc = meta.get("encoding").and_then(Json::as_str).unwrap_or("utf-8");
            if meta.get("bom").and_then(Json::as_bool) == Some(true) || !matches!(enc, "utf-8" | "ascii") {
                body.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
            }
            body.extend_from_slice(&m.data);
            match &out {
                Some(o) => std::fs::write(o, &body).map_err(|e| format!("{o}: {e}"))?,
                None => std::io::Write::write_all(&mut std::io::stdout(), &body).map_err(|e| e.to_string())?,
            }
            if let (Some(t), Some(path)) = (mm.get("table").and_then(Json::as_str), &table_path) {
                std::fs::write(path, t).map_err(|e| format!("{path}: {e}"))?;
                let kept = if base.is_empty() { String::new() } else { " (기존 대응표에 이어 썼어요)".to_string() };
                eprintln!("kmask: {}건을 가렸어요. 대응표: {path}{kept} (외부에 보내지 마세요)", findings.len());
            } else {
                eprintln!("kmask: {}건을 가렸어요.", findings.len());
            }
            Ok(())
        }
        "restore" => {
            let input = scanned.data.clone();
            let tp = table.ok_or("restore needs --table TABLE")?;
            let t = std::fs::read_to_string(&tp).map_err(|e| format!("{tp}: {e}"))?;
            let mut o = String::from("{\"table\":");
            kmask::json::push_str(&mut o, &t);
            o.push('}');
            let r = kmask::run("restore", &input, o.as_bytes());
            let rm = kmask::json::parse(&r.meta).map_err(|e| e.to_string())?;
            if let Some(e) = rm.get("message").and_then(Json::as_str) {
                return Err(format!("{tp}: {e}"));
            }
            match &out {
                Some(o) => std::fs::write(o, &r.data).map_err(|e| format!("{o}: {e}"))?,
                None => std::io::Write::write_all(&mut std::io::stdout(), &r.data).map_err(|e| e.to_string())?,
            }
            eprintln!("kmask: {}곳을 원래 값으로 되돌렸어요.", rm.get("replaced").and_then(Json::as_usize).unwrap_or(0));
            Ok(())
        }
        _ => unreachable!(),
    }
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("kmask: {e}");
            ExitCode::from(2)
        }
    }
}
