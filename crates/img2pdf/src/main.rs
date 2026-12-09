//! `img2pdf`: photos and scans into one PDF, JPEG byte for byte.
use std::process::ExitCode;

use img2pdf::json::Json;

const USAGE: &str = "사진을 PDF로 (img2pdf)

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
  --json      print what each page holds (metadata removed, orientation) as JSON
inspect prints one JSON object per file: format, size, orientation, location,
and whether it goes in as it is.";

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        println!("{USAGE}");
        return Ok(());
    }
    if args[0] == "inspect" {
        if args.len() < 2 {
            return Err(USAGE.into());
        }
        for f in &args[1..] {
            let d = std::fs::read(f).map_err(|e| format!("{f}: {e}"))?;
            println!("{}", img2pdf::inspect(&d).to_json());
        }
        return Ok(());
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
    while i < args.len() {
        let a = args[i].clone();
        let mut val = || {
            i += 1;
            args.get(i).cloned().ok_or(format!("{a} needs a value"))
        };
        match a.as_str() {
            "-o" | "--out" => out = Some(val()?),
            "--paper" => paper = val()?,
            "--margin" => margin = val()?.parse().map_err(|_| "--margin takes millimetres")?,
            "--fit" => fit = val()?,
            "--orient" => orient = val()?,
            "--turn" => {
                let v = val()?;
                let (n, q) = v.split_once('=').ok_or("--turn takes N=Q")?;
                let n: usize = n.parse().map_err(|_| "--turn takes N=Q")?;
                let q: i64 = q.parse().map_err(|_| "--turn takes N=Q")?;
                turns.push((n, q));
            }
            "--ignore-exif" => use_exif = false,
            "--json" => as_json = true,
            s if s.starts_with('-') => return Err(format!("unknown option {s}\n\n{USAGE}")),
            _ => files.push(a.clone()),
        }
        i += 1;
    }
    let out = out.ok_or("give the output file with -o OUT.pdf")?;
    if files.is_empty() {
        return Err(USAGE.into());
    }
    let mut input = Vec::new();
    let mut items = Vec::new();
    for (k, f) in files.iter().enumerate() {
        let d = std::fs::read(f).map_err(|e| format!("{f}: {e}"))?;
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
        return Err(format!("--turn {n}: there are {} pictures", files.len()));
    }
    let opts = Json::Obj(vec![
        ("paper".into(), Json::Str(paper)),
        ("margin_mm".into(), Json::Num(margin)),
        ("fit".into(), Json::Str(fit)),
        ("orient".into(), Json::Str(orient)),
        ("images".into(), Json::Arr(items)),
    ]);
    let (o, items) = img2pdf::parse_build(&opts).map_err(|e| e.message)?;
    let built = img2pdf::build(&input, &o, &items).map_err(|e| match e.index {
        Some(k) => format!("{}: {}", files[k], img2pdf::reason_text(e.code)),
        None => e.message,
    })?;
    std::fs::write(&out, &built.pdf).map_err(|e| format!("{out}: {e}"))?;
    if as_json {
        println!("{}", built.to_json());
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
        Err(e) => {
            eprintln!("img2pdf: {e}");
            ExitCode::from(2)
        }
    }
}
