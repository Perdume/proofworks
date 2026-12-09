//! `stampcut`: a seal or signature scan (PNG) → a transparent PNG of a set size.
use std::process::ExitCode;

use stampcut::json::{self, Json};

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "stampcut - 도장·서명 배경 제거: a seal or signature scan to a transparent PNG of a set size

usage:
  stampcut FILE.png [-o OUT.png] [--mm MM --dpi DPI] [options] [--json]
  stampcut inspect FILE

Keeps the ink, makes the paper transparent, cuts the picture to the ink and
writes a PNG (default OUT: FILE.stamp.png). The input is a PNG (any colour type,
not interlaced); the web page also reads JPEG, WebP, GIF and BMP.
inspect prints the format, size, DPI and orientation of any picture file.

options:
  -o, --output OUT   where to write the PNG
  --mm MM            long side of the result (a round seal's diameter) in mm
  --dpi DPI          resolution written in the PNG, and the scale for --mm
                     (default: the input's pHYs DPI, if any)
  --ink INK          auto (default), red, blue, black or #rrggbb
  --threshold N      cut on the 0..255 ink score (default: automatic)
  --softness N       edge softness 0..100 (default 35)
  --no-flatten       do not even out lighting and shadows
  --min-speck N      remove ink blobs under N pixels (default: by picture size)
  --recolor #rrggbb  paint all ink this colour
  --rotate DEG       clockwise rotation in degrees
  --crop X,Y,W,H     work on this part of the picture
  --no-trim          keep the whole frame instead of cutting to the ink
  --json             one JSON line: input, ok, findings, then what was found and made
                     (inspect always writes such a line)
  -h, --help         print this help
  -V, --version      print the version

exit status: 0 written, 1 not a picture this tool reads or no ink found, 2 usage
or I/O error";

fn take(args: &[String], i: &mut usize, flag: &str) -> Result<String, String> {
    *i += 1;
    args.get(*i).cloned().ok_or_else(|| format!("{flag} needs a value"))
}

fn num(s: &str, flag: &str) -> Result<Json, String> {
    s.trim().parse::<f64>().map(Json::Num).map_err(|_| format!("{flag}: not a number: {s}"))
}

fn run() -> Result<(), String> {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("{USAGE}");
        std::process::exit(cli::EXIT_USAGE);
    }
    if args[0] == "inspect" {
        let Some(f) = args.get(1) else { cli::usage_error("inspect needs a FILE") };
        let d = std::fs::read(f).map_err(|e| format!("{f}: {e}"))?;
        let o = stampcut::inspect(&d);
        let bad = o.meta.contains("\"error\"");
        let found = if bad {
            vec![cli::finding_json("stampcut/unknown-format", "high", "not a picture this tool reads")]
        } else {
            Vec::new()
        };
        println!("{}", cli::json_line(f, !bad, &found, &o.meta));
        if bad {
            eprintln!("stampcut: {f}: not a picture this tool reads");
            std::process::exit(cli::EXIT_FAIL);
        }
        return Ok(());
    }
    let (mut file, mut out, mut as_json) = (None, None, false);
    let mut opts: Vec<(String, Json)> = Vec::new();
    let mut i = 0;
    let mut operands_only = false;
    while i < args.len() {
        let a = args[i].as_str();
        if operands_only || a == "--" {
            if a != "--" || operands_only {
                if file.is_some() {
                    cli::usage_error(format_args!("one FILE at a time (got {a})"));
                }
                file = Some(a.to_string());
            }
            operands_only = true;
            i += 1;
            continue;
        }
        match a {
            "-o" | "--output" => out = Some(take(&args, &mut i, a)?),
            "--mm" => opts.push(("size_mm".into(), num(&take(&args, &mut i, a)?, a)?)),
            "--dpi" | "--threshold" | "--softness" | "--min-speck" | "--rotate" => {
                let key = a.trim_start_matches("--").replace('-', "_");
                opts.push((key, num(&take(&args, &mut i, a)?, a)?));
            }
            "--ink" | "--recolor" => opts.push((a[2..].into(), Json::Str(take(&args, &mut i, a)?))),
            "--no-flatten" => opts.push(("flatten".into(), Json::Bool(false))),
            "--no-trim" => opts.push(("trim".into(), Json::Bool(false))),
            "--crop" => {
                let v = take(&args, &mut i, a)?;
                let parts = v.split(',').map(|p| num(p, a)).collect::<Result<Vec<_>, _>>()?;
                opts.push(("crop".into(), Json::Arr(parts)));
            }
            "--json" => as_json = true,
            _ if a.starts_with('-') && a.len() > 1 => cli::usage_error(format_args!("unknown option '{a}'")),
            _ if file.is_none() => file = Some(a.to_string()),
            _ => cli::usage_error(format_args!("one FILE at a time (got {a})")),
        }
        i += 1;
    }
    let Some(file) = file else { cli::usage_error("no FILE given") };
    let data = std::fs::read(&file).map_err(|e| format!("{file}: {e}"))?;
    let img = match stampcut::png::decode(&data) {
        Ok(img) => img,
        Err(stampcut::png::DecodeError::NotPng) => rejected(
            &file,
            "not-png",
            "not a PNG (convert it to PNG first, or use the web page, which reads JPEG too)",
            as_json,
        ),
        Err(e) => rejected(&file, "damaged", &format!("{e:?}"), as_json),
    };
    if !opts.iter().any(|(k, _)| k == "dpi") {
        if let Some(d) = stampcut::png::dpi(&data) {
            opts.push(("dpi".into(), Json::Num(d.round())));
        }
    }
    opts.push(("width".into(), Json::Num(img.width as f64)));
    opts.push(("height".into(), Json::Num(img.height as f64)));
    let text = to_json(&Json::Obj(opts));
    let r = stampcut::run("export", &img.rgba, text.as_bytes());
    let meta = json::parse(&r.meta).map_err(|e| format!("internal: {e}"))?;
    if let Some(code) = meta.get("error").and_then(Json::as_str) {
        let msg = meta.get("message").and_then(Json::as_str).unwrap_or("");
        if code == "options" {
            cli::usage_error(format_args!("{msg}"));
        }
        rejected(&file, &code.replace('_', "-"), &format!("{msg} ({code})"), as_json);
    }
    let out = out.unwrap_or_else(|| {
        let stem = file.strip_suffix(".png").or_else(|| file.strip_suffix(".PNG")).unwrap_or(&file);
        format!("{stem}.stamp.png")
    });
    std::fs::write(&out, &r.data).map_err(|e| format!("{out}: {e}"))?;
    if as_json {
        let found = if meta.get("dpi").and_then(Json::as_f64).is_none() {
            let msg = "the picture does not say its DPI, so the PNG has no printed size: give --dpi (and --mm)";
            vec![cli::finding_json("stampcut/no-dpi", "low", msg)]
        } else {
            Vec::new()
        };
        println!("{}", cli::json_line(&file, true, &found, &r.meta));
    } else {
        let g = |k: &str| meta.get(k).and_then(Json::as_f64).unwrap_or(0.0);
        let size = match meta.get("dpi").and_then(Json::as_f64) {
            Some(d) => format!(", {:.1} x {:.1} mm at {d} DPI", g("mm_width"), g("mm_height")),
            None => String::new(),
        };
        eprintln!(
            "{out}: {} x {} px{size}, ink {}",
            g("width"),
            g("height"),
            meta.get("ink").and_then(Json::as_str).unwrap_or("?")
        );
    }
    Ok(())
}

/// A picture this tool cannot use: with --json its line (`ok` false, the reason
/// as a finding and as `error`), then exit 1.
fn rejected(file: &str, code: &str, why: &str, as_json: bool) -> ! {
    if as_json {
        let f = cli::finding_json(&format!("stampcut/{code}"), "high", why);
        println!("{}", cli::json_line(file, false, &[f], &format!("{{\"error\":{}}}", cli::json_str(why))));
    }
    eprintln!("stampcut: {file}: {why}");
    std::process::exit(cli::EXIT_FAIL)
}

fn to_json(v: &Json) -> String {
    let mut s = String::new();
    write(v, &mut s);
    s
}

fn write(v: &Json, s: &mut String) {
    match v {
        Json::Null => s.push_str("null"),
        Json::Bool(b) => s.push_str(if *b { "true" } else { "false" }),
        Json::Num(n) => s.push_str(&format!("{n}")),
        Json::Str(t) => json::push_str(s, t),
        Json::Arr(a) => {
            s.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    s.push(',');
                }
                write(x, s);
            }
            s.push(']');
        }
        Json::Obj(o) => {
            s.push('{');
            for (i, (k, x)) in o.iter().enumerate() {
                if i > 0 {
                    s.push(',');
                }
                json::push_str(s, k);
                s.push(':');
                write(x, s);
            }
            s.push('}');
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("stampcut: {e}");
            ExitCode::from(2)
        }
    }
}
