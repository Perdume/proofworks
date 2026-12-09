//! `safecopy`: the command line of the safe ID copy page.
//!
//! `check` reports what photos and PDFs still carry (metadata, the EXIF
//! thumbnail, bytes after the end; text left under covers, in old revisions
//! and unapplied redactions), never the text itself. `pdf` turns a finished
//! JPEG copy into a one-page PDF, optionally locked with a password.
#![forbid(unsafe_code)]

#[path = "cli_std.rs"]
mod cli;

use cli::{EXIT_FAIL, EXIT_OK, finding_json, json_line};
use maskcheck::{FindingKind, Tier};
use safecopy::{pdfcheck, pdfout, photo};
use std::io::{Read, Write};
use std::process::exit;

const USAGE: &str = "safecopy: 신분증 사본 안전하게 (safe ID copies), from the command line

usage:
  safecopy check [--json] <file>...
  safecopy pdf [--width-mm N] [--margin-mm N] [--password-file F] <copy.jpg> <out.pdf>

commands:
  check   what each photo or PDF still carries for whoever receives it:
          photos: GPS, the EXIF thumbnail (it is not covered by covers drawn
          on the picture), bytes after the end, other metadata;
          PDFs: text under covers, behind semi-transparent covers, invisible
          (OCR) text, unapplied redactions, pictures under covers, text of
          older revisions. Places, counts and kinds of data only: the text is
          never printed. Pictures inside a PDF are not decoded here (the page
          decodes them), so covers over a scan are reported as \"check\".
          With no file, one path per line of standard input; '-' reads a
          file from standard input.
  pdf     wraps a finished JPEG copy in a one-page PDF (pdfpages), sized so
          the card is --width-mm wide (default 85.6; a passport is 125) with
          --margin-mm around it (default 5). --password-file locks it with
          AES-256 (PDF 2.0 security handler, revision 6); the first line of
          the file is the password. '-' is standard input / output.

options:
  --json      one JSON line per input: {\"input\", \"ok\", \"findings\", ...}
  -h, --help  this help
  -V, --version

exit status: 0 nothing found / written, 1 something found or an input could
not be read, 2 usage or I/O error.

The page (apps/safecopy) does what the command line cannot: it decodes the
picture, so it also judges each cover (opaque, see-through, mosaic, blur)
and compares the EXIF thumbnail with the covers.
";

fn main() {
    cli::std_flags(USAGE);
    let mut args = std::env::args().skip(1);
    let cmd = args.next().unwrap_or_default();
    let rest: Vec<String> = args.collect();
    match cmd.as_str() {
        "check" => check(rest),
        "pdf" => pdf(rest),
        "" => {
            cli::stdin_or_usage(USAGE);
            cli::usage_error("missing command (check or pdf)")
        }
        c => {
            cli::reject_option(c);
            cli::usage_error(format_args!("unknown command '{c}'"))
        }
    }
}

fn read_input(path: &str) -> std::io::Result<Vec<u8>> {
    if path == "-" {
        let mut v = Vec::new();
        std::io::stdin().lock().read_to_end(&mut v)?;
        Ok(v)
    } else {
        std::fs::read(path)
    }
}

fn check(rest: Vec<String>) {
    let (mut json, mut ops) = (false, Vec::new());
    let mut it = rest.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--" => ops.extend(it.by_ref()),
            "--json" => json = true,
            _ => {
                cli::reject_option(&a);
                ops.push(a);
            }
        }
    }
    let ops = cli::operands_or_lines(ops, USAGE);
    let mut status = EXIT_OK;
    for path in &ops {
        let data = match read_input(path) {
            Ok(d) => d,
            Err(e) => cli::fatal(format_args!("{path}: {e}")),
        };
        match check_one(&data) {
            Ok((findings, report)) => {
                if !findings.is_empty() {
                    status = EXIT_FAIL;
                }
                if json {
                    let f: Vec<String> = findings.iter().map(|(r, s, m)| finding_json(&format!("safecopy/{r}"), s, m)).collect();
                    println!("{}", json_line(path, findings.is_empty(), &f, &report));
                } else if findings.is_empty() {
                    println!("{path}: nothing left behind");
                } else {
                    for (r, s, m) in &findings {
                        println!("{path}: {s}: {m} [{r}]");
                    }
                }
            }
            Err(e) => {
                status = EXIT_FAIL;
                if json {
                    println!("{{\"input\":{},\"ok\":false,\"findings\":[],\"error\":{}}}", cli::json_str(path), cli::json_str(&e));
                } else {
                    eprintln!("{}: {path}: {e}", cli::NAME);
                }
            }
        }
    }
    exit(status)
}

type Found = (String, &'static str, String);

fn check_one(d: &[u8]) -> Result<(Vec<Found>, String), String> {
    if d.starts_with(b"%PDF-") || d.windows(5).take(1024).any(|w| w == b"%PDF-") {
        return check_pdf(d);
    }
    let f = photo::facts(d)?;
    let mut out: Vec<Found> = Vec::new();
    if f.has_gps {
        out.push((String::from("gps"), "high", String::from("the file says where the photo was taken")));
    }
    if let Some(r) = &f.thumbnail {
        out.push((
            String::from("thumbnail"),
            "high",
            format!("an EXIF thumbnail ({} bytes) shows the picture before any cover drawn on it", r.len()),
        ));
    } else if f.has_thumbnail {
        out.push((String::from("thumbnail"), "high", String::from("an EXIF thumbnail shows the picture before any cover drawn on it")));
    }
    if f.trailer > 0 {
        out.push((
            String::from("trailer"),
            "high",
            format!("{} bytes after the end of the picture (a second picture, or what a cropping tool left)", f.trailer),
        ));
    }
    let private: Vec<&str> = f.metadata.iter().copied().filter(|m| !matches!(*m, "icc" | "trailer")).collect();
    if !private.is_empty() {
        let cam = f.camera.as_deref().map(|c| format!(", camera {c}")).unwrap_or_default();
        out.push((String::from("metadata"), "medium", format!("metadata the recipient does not need: {}{cam}", private.join(", "))));
    }
    if matches!(f.format, "heic" | "avif") {
        out.push((String::from("heic"), "low", String::from("HEIC/AVIF: browsers and many offices cannot open it; save the copy as JPEG")));
    }
    Ok((out, f.to_json()))
}

fn finding_text(k: FindingKind) -> &'static str {
    match k {
        FindingKind::CoveredText => "glyphs under an opaque cover (select and copy still gives them)",
        FindingKind::SemiCover => "glyphs behind a see-through cover",
        FindingKind::ImageUnderCover => "a picture under a cover (the cover is a separate object; the picture is whole)",
        FindingKind::InvisibleText => "invisible text (an OCR layer or render mode 3) over the page",
        FindingKind::UnappliedRedact => "a redaction marked but not applied",
        FindingKind::OldRevision => "glyphs an earlier revision of the file still has",
        FindingKind::ThumbnailLeak => "a thumbnail shows what a cover hides",
    }
}

fn check_pdf(d: &[u8]) -> Result<(Vec<Found>, String), String> {
    let r = pdfcheck::inspect(d, &[])?;
    let mut out: Vec<Found> = Vec::new();
    let mut one = |page: Option<usize>, l: &pdfcheck::Left| {
        let sev = if l.f.tier == Tier::Sure { "high" } else { "medium" };
        let at = page.map(|p| format!("page {}: ", p + 1)).unwrap_or_default();
        let n = if l.f.glyphs > 0 { format!("{} ", l.f.glyphs) } else { String::new() };
        let what = l.what.map(|w| format!(" ({w} 모양)")).unwrap_or_default();
        out.push((pdfcheck::kind_id(l.f.kind).to_string(), sev, format!("{at}{n}{}{what}", finding_text(l.f.kind))));
    };
    for (i, p) in r.pages.iter().enumerate() {
        for l in &p.left {
            one(Some(i), l);
        }
    }
    for l in &r.old {
        one(None, l);
    }
    // json_line writes the run's own "ok": drop the report's
    let j = r.to_json();
    let body = j.strip_prefix("{\"ok\":true,").or_else(|| j.strip_prefix("{\"ok\":false,")).map_or(j.clone(), |b| format!("{{{b}"));
    Ok((out, body))
}

fn pdf(rest: Vec<String>) {
    let (mut width, mut margin, mut pwfile) = (85.6f64, 5.0f64, None::<String>);
    let mut ops = Vec::new();
    let mut it = rest.into_iter();
    let num = |name: &str, v: Option<String>| -> f64 {
        let v = v.unwrap_or_else(|| cli::usage_error(format_args!("{name} needs a value")));
        v.parse::<f64>()
            .ok()
            .filter(|x| x.is_finite() && *x >= 0.0)
            .unwrap_or_else(|| cli::usage_error(format_args!("{name}: '{v}' is not a length in mm")))
    };
    while let Some(a) = it.next() {
        match a.as_str() {
            "--" => ops.extend(it.by_ref()),
            "--width-mm" => width = num("--width-mm", it.next()),
            "--margin-mm" => margin = num("--margin-mm", it.next()),
            "--password-file" => pwfile = Some(it.next().unwrap_or_else(|| cli::usage_error("--password-file needs a file"))),
            _ => {
                cli::reject_option(&a);
                ops.push(a);
            }
        }
    }
    if ops.len() != 2 {
        cli::usage_error("pdf takes <copy.jpg> <out.pdf>");
    }
    if width <= 0.0 {
        cli::usage_error("--width-mm must be more than 0");
    }
    let jpeg = read_input(&ops[0]).unwrap_or_else(|e| cli::fatal(format_args!("{}: {e}", ops[0])));
    let mut out = match pdfout::make(&jpeg, width, margin) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{}: {}: {e}", cli::NAME, ops[0]);
            exit(EXIT_FAIL)
        }
    };
    if let Some(f) = pwfile {
        let text = std::fs::read_to_string(&f).unwrap_or_else(|e| cli::fatal(format_args!("{f}: {e}")));
        let pw = text.lines().next().unwrap_or("").to_string();
        if pw.is_empty() {
            cli::fatal(format_args!("{f}: the first line (the password) is empty"));
        }
        let mut rng = vec![0u8; safecopy::standin::pdfsec::RANDOM_BYTES + 24];
        std::fs::File::open("/dev/urandom")
            .and_then(|mut u| u.read_exact(&mut rng))
            .unwrap_or_else(|e| cli::fatal(format_args!("/dev/urandom: {e}")));
        out = pdfout::lock(&out, &pw, &rng).unwrap_or_else(|e| cli::fatal(e));
    }
    let written = if ops[1] == "-" { std::io::stdout().lock().write_all(&out) } else { std::fs::write(&ops[1], &out) };
    written.unwrap_or_else(|e| cli::fatal(format_args!("{}: {e}", ops[1])));
    exit(EXIT_OK)
}
