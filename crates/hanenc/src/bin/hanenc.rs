//! `hanenc`: detect and convert Korean text encodings from the command line.

use std::io::{Read, Write};
use std::process::ExitCode;

use hanenc::cp949::Fallback;
use hanenc::{Confidence, Encoding, Reason, cp949, detect, normalize, utf8, utf16, winname};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
hanenc: Korean text encodings without guesswork

usage:
  hanenc detect FILE...
      Which encoding each file is in (utf-8, cp949, utf-16le/be, ascii, mixed),
      how sure, and why.
  hanenc convert [--from auto|utf-8|cp949|utf-16le|utf-16be|mixed]
                 [--to utf-8|utf-8-bom|cp949|utf-16le|utf-16be]
                 [--fallback question|drop|similar|ncr] [--nfc] [-o OUT] FILE
      Re-encode FILE (default --from auto --to utf-8). Characters CP949 cannot
      hold are listed on stderr with what was written instead (default
      --fallback similar). --nfc composes Hangul split into jamo (Mac text).
  hanenc nfc|nfd|nfkc|nfkd [FILE]
      Normalize UTF-8 text from FILE or stdin to stdout.
  hanenc winname NAME...
      What Windows refuses in each file name, and a name it accepts.

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 ok, 1 findings (convert: unmappable characters; winname: refused
names; detect: low confidence or decoding errors), 2 usage or I/O error";

fn read_input(path: Option<&str>) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    match path {
        None | Some("-") => std::io::stdin().read_to_end(&mut buf).map(|_| buf).map_err(|e| format!("stdin: {e}")),
        Some(p) => std::fs::read(p).map_err(|e| format!("{p}: {e}")),
    }
}

fn reason_text(r: Reason) -> String {
    match r {
        Reason::Empty => "empty".into(),
        Reason::Bom => "byte order mark".into(),
        Reason::AsciiOnly => "only ASCII bytes".into(),
        Reason::Utf8 { multibyte } => format!("valid UTF-8 ({multibyte} non-ASCII characters), not valid CP949"),
        Reason::Cp949 { hangul, rare } => {
            format!("not valid UTF-8; valid CP949 with {hangul} Hangul syllables ({rare} outside KS X 1001)")
        }
        Reason::BothValid { utf8_score, cp949_score } => {
            format!("valid as both UTF-8 and CP949; plausibility UTF-8 {utf8_score}, CP949 {cp949_score}")
        }
        Reason::Utf16 { zeros, plausible_permille } => format!(
            "no byte order mark; clean as UTF-16 with {zeros} zero high bytes, {}.{}% ordinary text",
            plausible_permille / 10,
            plausible_permille % 10
        ),
        Reason::MixedLines { utf8_lines, cp949_lines } => {
            format!("{utf8_lines} lines are UTF-8 and {cp949_lines} lines are CP949")
        }
        Reason::Damaged { utf8_errors, cp949_errors } => {
            format!("damaged: {utf8_errors} errors as UTF-8, {cp949_errors} as CP949")
        }
    }
}

fn confidence_name(c: Confidence) -> &'static str {
    match c {
        Confidence::Certain => "certain",
        Confidence::High => "high",
        Confidence::Medium => "medium",
        Confidence::Low => "low",
    }
}

fn cmd_detect(files: &[String]) -> Result<u8, String> {
    if files.is_empty() {
        return Err("detect: give at least one FILE".into());
    }
    let mut status = 0;
    for f in files {
        let bytes = read_input(Some(f))?;
        let d = detect(&bytes);
        let mut line = format!(
            "{f}: {}{} ({} confidence): {}",
            d.encoding.name(),
            if d.bom_len > 0 { " with BOM" } else { "" },
            confidence_name(d.confidence),
            reason_text(d.reason)
        );
        if let Some(alt) = d.alternative {
            line.push_str(&format!("; could also be {}", alt.name()));
        }
        if d.errors > 0 {
            line.push_str(&format!("; {} undecodable sequences", d.errors));
        }
        println!("{line}");
        if d.confidence <= Confidence::Low || d.errors > 0 {
            status = 1;
        }
    }
    Ok(status)
}

fn cmd_convert(args: &[String]) -> Result<u8, String> {
    let mut from = None;
    let mut to = "utf-8".to_string();
    let mut fallback = Fallback::Similar;
    let mut compose = false;
    let mut out_path = None;
    let mut file = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = |name: &str| it.next().cloned().ok_or_else(|| format!("convert: {name} needs a value"));
        match a.as_str() {
            "--from" => {
                let v = value("--from")?;
                from = if v == "auto" {
                    None
                } else {
                    Some(Encoding::from_name(&v).ok_or_else(|| format!("convert: unknown encoding {v}"))?)
                };
            }
            "--to" => to = value("--to")?,
            "--fallback" => {
                fallback = match value("--fallback")?.as_str() {
                    "question" => Fallback::Question,
                    "drop" => Fallback::Drop,
                    "similar" => Fallback::Similar,
                    "ncr" => Fallback::NumericRef,
                    v => return Err(format!("convert: unknown fallback {v}")),
                }
            }
            "--nfc" => compose = true,
            "-o" | "--output" => out_path = Some(value("-o")?),
            s if s.starts_with('-') && s != "-" => return Err(format!("convert: unknown option {s}")),
            s => {
                if file.replace(s.to_string()).is_some() {
                    return Err("convert: give one FILE".into());
                }
            }
        }
    }
    let bytes = read_input(file.as_deref())?;
    let enc = match from {
        Some(e) => e,
        None => {
            let d = detect(&bytes);
            eprintln!(
                "detected {} ({} confidence): {}",
                d.encoding.name(),
                confidence_name(d.confidence),
                reason_text(d.reason)
            );
            d.encoding
        }
    };
    let decoded = hanenc::decode_as(&bytes, enc);
    if decoded.errors > 0 {
        eprintln!(
            "warning: {} undecodable sequences became U+FFFD (first at byte {})",
            decoded.errors,
            decoded.first_error.unwrap_or(0)
        );
    }
    let text = if compose { normalize::nfc(&decoded.text) } else { decoded.text };
    let mut status = 0;
    let out = match to.as_str() {
        "utf-8" | "utf8" => text.into_bytes(),
        "utf-8-bom" | "utf8-bom" | "utf-8-sig" => utf8::encode_with_bom(&text),
        "utf-16le" => utf16::encode(&text, utf16::Endian::Little, true),
        "utf-16be" => utf16::encode(&text, utf16::Endian::Big, true),
        "cp949" | "euc-kr" | "ansi" => {
            let e = cp949::encode(&text, fallback);
            if !e.unmappable.is_empty() {
                status = 1;
                eprintln!("{} places CP949 cannot hold:", e.unmappable.len());
                let mut seen: Vec<(&str, &str, usize)> = Vec::new();
                for u in &e.unmappable {
                    match seen.iter_mut().find(|(t, _, _)| *t == u.text) {
                        Some(s) => s.2 += 1,
                        None => seen.push((&u.text, &u.replacement, 1)),
                    }
                }
                for (t, r, n) in seen {
                    let cps: Vec<String> = t.chars().map(|c| format!("U+{:04X}", c as u32)).collect();
                    eprintln!("  {t} ({}) x{n} -> {:?}", cps.join(" "), r);
                }
            }
            e.bytes
        }
        v => return Err(format!("convert: unknown target {v}")),
    };
    match out_path {
        Some(p) => std::fs::write(&p, &out).map_err(|e| format!("{p}: {e}"))?,
        None => std::io::stdout().write_all(&out).map_err(|e| format!("stdout: {e}"))?,
    }
    Ok(status)
}

fn cmd_normalize(form: &str, args: &[String]) -> Result<u8, String> {
    let bytes = read_input(args.first().map(String::as_str))?;
    let text = String::from_utf8(bytes).map_err(|e| format!("{form}: input is not UTF-8 ({e})"))?;
    let out = match form {
        "nfc" => normalize::nfc(&text),
        "nfd" => normalize::nfd(&text),
        "nfkc" => normalize::nfkc(&text),
        _ => normalize::nfkd(&text),
    };
    std::io::stdout().write_all(out.as_bytes()).map_err(|e| format!("stdout: {e}"))?;
    Ok(0)
}

fn cmd_winname(names: &[String]) -> Result<u8, String> {
    let mut status = 0;
    for n in names {
        let issues = winname::check(n);
        if issues.is_empty() {
            println!("{n:?}: ok");
            continue;
        }
        status = 1;
        let what: Vec<String> = issues
            .iter()
            .map(|i| match i.problem {
                winname::Problem::Empty => "empty".into(),
                winname::Problem::DotName => "`.` or `..`".into(),
                winname::Problem::ForbiddenChar(c) => format!("forbidden {c:?}"),
                winname::Problem::ControlChar(c) => format!("control U+{:04X}", c as u32),
                winname::Problem::Reserved => "device name".into(),
                winname::Problem::TrailingDotOrSpace => "ends in space or period".into(),
                winname::Problem::TooLong(u) => format!("{u} UTF-16 units (max 255)"),
            })
            .collect();
        println!("{n:?}: {} -> {:?}", what.join(", "), winname::sanitize(n, winname::Replacement::Underscore));
    }
    Ok(status)
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("detect") => cmd_detect(&args[1..]),
        Some("convert") => cmd_convert(&args[1..]),
        Some(f @ ("nfc" | "nfd" | "nfkc" | "nfkd")) => cmd_normalize(f, &args[1..]),
        Some("winname") => cmd_winname(&args[1..]),
        Some("-h" | "--help" | "help") => {
            println!("{USAGE}");
            Ok(0)
        }
        _ => Err(USAGE.to_string()),
    };
    match result {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}
