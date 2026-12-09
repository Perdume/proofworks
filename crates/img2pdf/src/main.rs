//! `img2pdf`: photos and scans into one PDF, JPEG byte for byte.
use std::process::ExitCode;

use img2pdf::json::Json;

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "img2pdf - 사진을 PDF로: photos and scans into one PDF, JPEG byte for byte

usage:
  img2pdf IMAGE... -o OUT.pdf [--paper a4|letter|original] [--margin MM]
          [--fit contain|cover] [--orient auto|portrait|landscape]
          [--turn N=Q]... [--ignore-exif] [--json]
  img2pdf inspect IMAGE...

One page per IMAGE, in order. JPEG files go into the PDF byte for byte after
their metadata (EXIF with the location, XMP, comments, data after the picture)
is removed, so the picture's quality does not change; each page shows the photo
the way its EXIF orientation says. PNG files without transparency or
interlacing go in as their compressed pixel data. Other formats (WebP, HEIC,
transparent PNG) are refused: convert them to JPEG first (the web app does it
in the browser).

  --paper     a4 (default), letter, or original (the picture's own size at its
              DPI, 96 when the file does not say)
  --margin    margin on every side in millimetres (default 0)
  --fit       contain (default: the whole picture) or cover (fill the page)
  --orient    auto (default: landscape pages for wide pictures), portrait, landscape
  --turn N=Q  turn picture N (1-based) Q quarter turns clockwise (Q may be negative)
  --ignore-exif  show every picture as stored, ignoring EXIF orientation
  --json      one JSON line: input (the pictures), ok, findings (locations removed,
              or the picture that cannot go in), then what each page holds
  -h, --help     this text;  -V, --version  the version
inspect prints one JSON line per file: input, ok (a picture was read), findings
(why it cannot go in as it is, location data), then format, size, orientation,
location and whether it goes in as it is.

exit status: 0 the PDF was written (inspect: every file read); 1 a picture
cannot go in as it is (WebP, HEIC, transparent PNG, damaged); 2 usage error
or a file that cannot be read or written.";

enum Fail {
    Refused(String),
    Io(String),
    Usage(String),
}

fn run() -> Result<(), Fail> {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        return Err(Fail::Usage("give the pictures and -o OUT.pdf".into()));
    }
    if args[0] == "inspect" {
        let files = cli::operands(args[1..].to_vec());
        if files.is_empty() {
            return Err(Fail::Usage("inspect needs at least one picture".into()));
        }
        let mut refused = false;
        for f in &files {
            let d = std::fs::read(f).map_err(|e| Fail::Io(format!("{f}: {e}")))?;
            let i = img2pdf::inspect(&d);
            let unknown = i.format == "unknown";
            refused |= unknown;
            let mut found = Vec::new();
            if let (false, Some(r)) = (i.direct, i.reason) {
                let sev = if unknown { "high" } else { "medium" };
                found.push(cli::finding_json(&format!("img2pdf/{}", cli::kebab(r)), sev, img2pdf::reason_text(r)));
            }
            if i.has_gps {
                let msg = "the photo records where it was taken (removed when it goes into the PDF)";
                found.push(cli::finding_json("img2pdf/location", "low", msg));
            }
            println!("{}", cli::json_line(f, !unknown, &found, &i.to_json()));
        }
        return if refused {
            Err(Fail::Refused("some files are not pictures".into()))
        } else {
            Ok(())
        };
    }
    let mut files: Vec<String> = Vec::new();
    let mut out: Option<String> = None;
    let (mut paper, mut margin, mut fit, mut orient) = (
        "a4".to_string(),
        0.0f64,
        "contain".to_string(),
        "auto".to_string(),
    );
    let mut turns: Vec<(usize, i64)> = Vec::new();
    let (mut use_exif, mut as_json) = (true, false);
    let mut i = 0;
    let usage = |m: &str| Fail::Usage(m.to_string());
    while i < args.len() {
        let a = args[i].clone();
        let mut val = || {
            i += 1;
            args.get(i)
                .cloned()
                .ok_or(Fail::Usage(format!("{a} needs a value")))
        };
        match a.as_str() {
            "-o" | "--out" => out = Some(val()?),
            "--paper" => paper = val()?,
            "--margin" => {
                margin = val()?
                    .parse()
                    .map_err(|_| usage("--margin takes millimetres"))?
            }
            "--fit" => fit = val()?,
            "--orient" => orient = val()?,
            "--turn" => {
                let v = val()?;
                let (n, q) = v.split_once('=').ok_or(usage("--turn takes N=Q"))?;
                let n: usize = n.parse().map_err(|_| usage("--turn takes N=Q"))?;
                let q: i64 = q.parse().map_err(|_| usage("--turn takes N=Q"))?;
                turns.push((n, q));
            }
            "--ignore-exif" => use_exif = false,
            "--json" => as_json = true,
            "--" => {
                files.extend(args[i + 1..].iter().cloned());
                break;
            }
            s if s.starts_with('-') && s.len() > 1 => {
                return Err(Fail::Usage(format!("unknown option '{s}'")));
            }
            _ => files.push(a.clone()),
        }
        i += 1;
    }
    let out = out.ok_or(usage("give the output file with -o OUT.pdf"))?;
    if files.is_empty() {
        return Err(usage("give at least one picture"));
    }
    let mut input = Vec::new();
    let mut items = Vec::new();
    for (k, f) in files.iter().enumerate() {
        let d = std::fs::read(f).map_err(|e| Fail::Io(format!("{f}: {e}")))?;
        let q: i64 = turns
            .iter()
            .filter(|(n, _)| *n == k + 1)
            .map(|(_, q)| q)
            .sum();
        items.push(Json::Obj(vec![
            ("len".into(), Json::Num(d.len() as f64)),
            ("turns".into(), Json::Num(q.rem_euclid(4) as f64)),
            ("exif".into(), Json::Bool(use_exif)),
        ]));
        input.extend_from_slice(&d);
    }
    if let Some((n, _)) = turns.iter().find(|(n, _)| *n == 0 || *n > files.len()) {
        return Err(Fail::Usage(format!(
            "--turn {n}: there are {} pictures",
            files.len()
        )));
    }
    let opts = Json::Obj(vec![
        ("paper".into(), Json::Str(paper)),
        ("margin_mm".into(), Json::Num(margin)),
        ("fit".into(), Json::Str(fit)),
        ("orient".into(), Json::Str(orient)),
        ("images".into(), Json::Arr(items)),
    ]);
    let (o, items) = img2pdf::parse_build(&opts).map_err(|e| Fail::Usage(e.message))?;
    let built = img2pdf::build(&input, &o, &items).map_err(|e| match e.index {
        Some(k) => {
            let why = img2pdf::reason_text(e.code);
            if as_json {
                // A refused picture is a line too (CLI.md), still exit 1.
                let f = cli::finding_with(
                    &format!("img2pdf/{}", cli::kebab(e.code)),
                    "high",
                    why,
                    &format!("\"file\":{}", cli::json_str(&files[k])),
                );
                println!("{}", cli::json_line_all(&files, false, &[f], "{}"));
            }
            Fail::Refused(format!("{}: {why}", files[k]))
        }
        None => Fail::Usage(e.message),
    })?;
    std::fs::write(&out, &built.pdf).map_err(|e| Fail::Io(format!("{out}: {e}")))?;
    if as_json {
        let found: Vec<String> = built
            .pages
            .iter()
            .enumerate()
            .filter(|(_, p)| p.gps_removed)
            .map(|(k, _)| {
                let msg = format!("{}: the location the photo recorded was removed", files[k]);
                cli::finding_with("img2pdf/location-removed", "low", &msg, &format!("\"page\":{}", k + 1))
            })
            .collect();
        println!("{}", cli::json_line_all(&files, true, &found, &built.to_json()));
    } else {
        let gps = built.pages.iter().filter(|p| p.gps_removed).count();
        let removed: usize = built.pages.iter().map(|p| p.removed_bytes).sum();
        eprintln!(
            "{out}: {} pages, {} bytes; metadata removed: {removed} bytes{}",
            built.pages.len(),
            built.pdf.len(),
            if gps > 0 {
                format!(" (location from {gps} photos)")
            } else {
                String::new()
            }
        );
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(Fail::Usage(m)) => cli::usage_error(m),
        Err(Fail::Io(m)) => cli::fatal(m),
        Err(Fail::Refused(m)) => {
            eprintln!("img2pdf: {m}");
            ExitCode::from(1)
        }
    }
}
