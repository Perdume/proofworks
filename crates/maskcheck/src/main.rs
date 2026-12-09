//! `maskcheck` command line: was it really masked?
use maskcheck::{
    BoxKind, Finding, FindingKind, Gray, NoiseFloor, Rect, Tier, box_report, find_boxes,
    old_revision_finding, paint_doc_from_json, pdf_page, revision_diff, thumb_leak,
};
use std::process::exit;

#[rustfmt::skip] // a byte-for-byte copy of scripts/cli_std.rs (scripts/cli-sync.sh)
#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "maskcheck: was it really masked? Photos and PDF paint logs (zero dependencies)

usage:
  maskcheck image [--json] [--lossless] [--box x,y,w,h]... <file.pgm>
      how each box was covered: opaque (safe), semi-transparent, mosaic, blurred
      or not masked (all four can be undone). Without --box, finds covered
      boxes itself (blurred boxes are not found: mark them with --box).
      Grey PGM (P5) only; turn a photo into one first:  convert photo.jpg photo.pgm
      --lossless   the photo was never JPEG (PNG, a screenshot): any variation
                   inside a box means something is left
  maskcheck thumb [--json] <photo.pgm> <thumbnail.pgm> --box x,y,w,h...
      whether the EXIF thumbnail (made before the boxes were covered) still shows
      what the boxes hide; boxes in the photo's pixels
  maskcheck pdflog [--json] <paintlog.json>
      text left under covers, rectangles over image pixels that are still there,
      invisible OCR text over masked pixels, unapplied redactions, page by page.
      The paint log is what the bundle writes from a PDF (README: format)
  maskcheck revdiff [--json] <old.txt> <new.txt>
      how many characters an earlier revision's text has that the last one lacks,
      and where (byte ranges in old.txt); never the characters themselves
  maskcheck -h | --help
  maskcheck -V | --version

A file may be - for standard input. Nothing prints hidden text: findings give
places and counts only. Making a PGM or a paint log is the caller's job; the
safecopy page does all of it in the browser.

--json writes one line per input: {\"input\",\"ok\",\"findings\",...} (CLI.md); a file
that cannot be read or parsed is {\"input\",\"ok\":false,\"error\"}.

exit status: 0 nothing left behind (every box opaque, no finding), 1 something can be
recovered (or the input was refused), 2 usage or I/O error";

struct Opts {
    json: bool,
    lossless: bool,
    boxes: Vec<Rect>,
    files: Vec<String>,
}

fn parse(args: &[String]) -> Opts {
    let mut o = Opts {
        json: false,
        lossless: false,
        boxes: Vec::new(),
        files: Vec::new(),
    };
    let mut it = args.iter();
    let mut ended = false;
    while let Some(a) = it.next() {
        if ended {
            o.files.push(a.clone());
            continue;
        }
        match a.as_str() {
            "--" => ended = true,
            "--json" => o.json = true,
            "--lossless" => o.lossless = true,
            "--box" => {
                let Some(v) = it.next() else {
                    cli::usage_error("--box needs x,y,w,h")
                };
                o.boxes.push(rect(v));
            }
            s if s.starts_with("--box=") => o.boxes.push(rect(&s[6..])),
            s => {
                cli::reject_option(s);
                o.files.push(s.to_string());
            }
        }
    }
    o
}

fn rect(v: &str) -> Rect {
    let n: Vec<Option<u32>> = v.split(',').map(|p| p.trim().parse().ok()).collect();
    match n.as_slice() {
        [Some(x), Some(y), Some(w), Some(h)] if *w > 0 && *h > 0 => Rect::new(*x, *y, *w, *h),
        _ => cli::usage_error(format_args!(
            "--box wants x,y,w,h (whole pixels, w and h > 0), not '{v}'"
        )),
    }
}

fn read(path: &str) -> Result<Vec<u8>, String> {
    if path == "-" {
        use std::io::Read;
        let mut v = Vec::new();
        std::io::stdin()
            .lock()
            .read_to_end(&mut v)
            .map_err(|e| format!("cannot read standard input: {e}"))?;
        return Ok(v);
    }
    std::fs::read(path).map_err(|e| format!("{path}: {e}"))
}

/// Reads the file; under --json a failure is one error line and exit 1.
fn read_or_exit(path: &str, json: bool) -> Vec<u8> {
    match read(path) {
        Ok(b) => b,
        Err(e) => fail_input(path, json, &e, true),
    }
}

/// An input that cannot be used: an error line (--json, exit 1) or a
/// message (exit 2 for I/O, 1 for refused content).
fn fail_input(path: &str, json: bool, msg: &str, io: bool) -> ! {
    if json {
        println!(
            "{}",
            cli::json_line(
                path,
                false,
                &[],
                &format!("{{\"error\":{}}}", cli::json_str(msg))
            )
        );
        exit(cli::EXIT_FAIL);
    }
    eprintln!("maskcheck: {msg}");
    exit(if io { cli::EXIT_USAGE } else { cli::EXIT_FAIL })
}

/// A binary greymap (P5, maxval <= 255).
fn pgm(b: &[u8]) -> Result<(usize, usize, Vec<u8>), String> {
    let hint = "not a grey PGM (P5); convert it first, e.g.  convert photo.jpg photo.pgm";
    if !b.starts_with(b"P5") {
        return Err(hint.into());
    }
    let mut i = 2;
    let mut nums = [0usize; 3];
    for n in nums.iter_mut() {
        loop {
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < b.len() && b[i] == b'#' {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            } else {
                break;
            }
        }
        let st = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        *n = std::str::from_utf8(&b[st..i])
            .ok()
            .and_then(|s| s.parse().ok())
            .ok_or(hint)?;
    }
    if i >= b.len() || !b[i].is_ascii_whitespace() {
        return Err(hint.into());
    }
    i += 1;
    let [w, h, max] = nums;
    if max == 0 || max > 255 {
        return Err("16-bit PGM: write 8-bit grey (convert ... -depth 8 photo.pgm)".into());
    }
    let n = w
        .checked_mul(h)
        .filter(|&n| n > 0 && n <= 1 << 28)
        .ok_or("PGM size out of range")?;
    if b.len() < i + n {
        return Err("PGM is shorter than its width x height".into());
    }
    let mut px = b[i..i + n].to_vec();
    if max != 255 {
        px.iter_mut()
            .for_each(|v| *v = ((*v as usize).min(max) * 255 / max) as u8);
    }
    Ok((w, h, px))
}

fn kind_name(k: &BoxKind) -> &'static str {
    match k {
        BoxKind::Opaque { .. } => "opaque",
        BoxKind::SemiTransparent => "semi-transparent",
        BoxKind::Mosaic { .. } => "mosaic",
        BoxKind::Blurred => "blurred",
        BoxKind::NotMasked => "not-masked",
    }
}

fn kind_text(k: &BoxKind) -> String {
    match k {
        BoxKind::Opaque { luma } => format!("opaque (grey {luma}): safe"),
        BoxKind::SemiTransparent => {
            "semi-transparent: the detail is still there under the tint".into()
        }
        BoxKind::Mosaic { block } => format!("mosaic ({block} px blocks): can be matched back"),
        BoxKind::Blurred => "blurred: can be matched back".into(),
        BoxKind::NotMasked => "not masked".into(),
    }
}

fn r4(r: &Rect) -> String {
    format!("[{},{},{},{}]", r.x, r.y, r.w, r.h)
}

fn image(o: Opts) {
    let [path] = o.files.as_slice() else {
        cli::usage_error("image takes one PGM file")
    };
    let b = read_or_exit(path, o.json);
    let (w, h, px) = pgm(&b).unwrap_or_else(|e| fail_input(path, o.json, &e, false));
    let img = Gray::new(w, h, &px).expect("sized above");
    let q = if o.lossless {
        NoiseFloor::LOSSLESS
    } else {
        NoiseFloor::JPEG
    };
    let found: Vec<(Rect, BoxKind, Option<maskcheck::BoxReport>)> = if o.boxes.is_empty() {
        find_boxes(&img)
            .into_iter()
            .map(|(r, k)| (r, k, None))
            .collect()
    } else {
        o.boxes
            .iter()
            .map(|&r| {
                let rep = box_report(&img, r, q);
                (r, rep.kind, Some(rep))
            })
            .collect()
    };
    let bad = found.iter().filter(|(_, k, _)| !k.is_opaque()).count();
    if o.json {
        let mut findings = Vec::new();
        let mut boxes = Vec::new();
        for (r, k, rep) in &found {
            let mut extra = format!("\"box\":{},\"kind\":\"{}\"", r4(r), kind_name(k));
            match k {
                BoxKind::Opaque { luma } => extra += &format!(",\"luma\":{luma}"),
                BoxKind::Mosaic { block } => extra += &format!(",\"block\":{block}"),
                _ => {}
            }
            if let Some(rep) = rep {
                extra += &format!(
                    ",\"inner_std\":{:.2},\"sharpness\":{:.3}",
                    rep.inner_std, rep.sharpness
                );
            }
            boxes.push(format!("{{{extra}}}"));
            if !k.is_opaque() {
                findings.push(cli::finding_with(
                    &format!("maskcheck/{}", kind_name(k)),
                    "high",
                    &format!(
                        "box {},{},{},{}: {}; cover it with an opaque fill",
                        r.x,
                        r.y,
                        r.w,
                        r.h,
                        kind_text(k)
                    ),
                    &extra,
                ));
            }
        }
        let report = format!(
            "{{\"size\":[{w},{h}],\"searched\":{},\"boxes\":[{}]}}",
            o.boxes.is_empty(),
            boxes.join(",")
        );
        println!("{}", cli::json_line(path, bad == 0, &findings, &report));
    } else {
        if found.is_empty() {
            println!(
                "{path}: no covered box found (blurred boxes are not searched for: mark them with --box)"
            );
        }
        for (r, k, rep) in &found {
            let m = rep
                .map(|p| {
                    format!(
                        "  [inside std {:.2}, sharpness {:.3}]",
                        p.inner_std, p.sharpness
                    )
                })
                .unwrap_or_default();
            println!(
                "{path}: box {},{},{},{}: {}{m}",
                r.x,
                r.y,
                r.w,
                r.h,
                kind_text(k)
            );
        }
    }
    exit(if bad == 0 {
        cli::EXIT_OK
    } else {
        cli::EXIT_FAIL
    })
}

fn thumb(o: Opts) {
    let [main_p, thumb_p] = o.files.as_slice() else {
        cli::usage_error("thumb takes the photo and the thumbnail (two PGM files)")
    };
    if o.boxes.is_empty() {
        cli::usage_error("thumb needs the covered boxes: --box x,y,w,h");
    }
    let input = vec![main_p.clone(), thumb_p.clone()];
    let load = |p: &str| {
        let b = read_or_exit(p, o.json);
        pgm(&b).unwrap_or_else(|e| fail_input(p, o.json, &e, false))
    };
    let (mw, mh, mpx) = load(main_p);
    let (tw, th, tpx) = load(thumb_p);
    let leak = thumb_leak(
        &Gray::new(mw, mh, &mpx).expect("sized"),
        &Gray::new(tw, th, &tpx).expect("sized"),
        &o.boxes,
    );
    if o.json {
        let findings: Vec<String> = leak
            .iter()
            .map(|r| {
                cli::finding_with(
                    "maskcheck/thumbnail-leak",
                    "high",
                    &format!("the thumbnail still shows what box {},{},{},{} covers; save the photo without its EXIF thumbnail", r.x, r.y, r.w, r.h),
                    &format!("\"box\":{}", r4(r)),
                )
            })
            .collect();
        println!(
            "{}",
            cli::json_line_all(&input, leak.is_empty(), &findings, "{}")
        );
    } else if leak.is_empty() {
        println!("{thumb_p}: the thumbnail matches the covered photo");
    } else {
        for r in &leak {
            println!(
                "{thumb_p}: shows what box {},{},{},{} covers (made before the cover)",
                r.x, r.y, r.w, r.h
            );
        }
    }
    exit(if leak.is_empty() {
        cli::EXIT_OK
    } else {
        cli::EXIT_FAIL
    })
}

fn rule(k: FindingKind) -> &'static str {
    match k {
        FindingKind::CoveredText => "covered-text",
        FindingKind::SemiCover => "semi-cover",
        FindingKind::ImageUnderCover => "image-under-cover",
        FindingKind::InvisibleText => "invisible-text",
        FindingKind::UnappliedRedact => "unapplied-redact",
        FindingKind::OldRevision => "old-revision",
        FindingKind::ThumbnailLeak => "thumbnail-leak",
    }
}

fn explain(f: &Finding) -> String {
    let n = f.glyphs;
    match f.kind {
        FindingKind::CoveredText => format!(
            "{n} characters under a cover are still in the file (copy, search and text extraction get them)"
        ),
        FindingKind::SemiCover => format!("{n} characters under a see-through cover"),
        FindingKind::ImageUnderCover => {
            "a box over a picture: the picture's pixels under it are still there".into()
        }
        FindingKind::InvisibleText => {
            format!("{n} invisible OCR characters over pixels that were masked")
        }
        FindingKind::UnappliedRedact => {
            format!("a redaction mark never applied ({n} characters under it)")
        }
        FindingKind::OldRevision => {
            format!("an earlier revision has {n} characters the last one lacks")
        }
        FindingKind::ThumbnailLeak => "the thumbnail shows what the cover hides".into(),
    }
}

fn num(v: f32) -> String {
    let s = format!("{:.2}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

fn pdflog(o: Opts) {
    let [path] = o.files.as_slice() else {
        cli::usage_error("pdflog takes one paint-log JSON file")
    };
    let b = read_or_exit(path, o.json);
    let s = String::from_utf8(b)
        .unwrap_or_else(|_| fail_input(path, o.json, "the paint log is not UTF-8", false));
    let doc = paint_doc_from_json(&s).unwrap_or_else(|e| {
        fail_input(
            path,
            o.json,
            &format!("paint log: {} (byte {})", e.msg, e.at),
            false,
        )
    });
    let mut all: Vec<(usize, Finding)> = Vec::new();
    for (i, p) in doc.pages.iter().enumerate() {
        let cb = |id, r| doc.images.region(id, r);
        for f in pdf_page(&p.log, &p.annots, &cb, p.area) {
            all.push((i + 1, f));
        }
    }
    if o.json {
        let findings: Vec<String> = all
            .iter()
            .map(|(pg, f)| {
                cli::finding_with(
                    &format!("maskcheck/{}", rule(f.kind)),
                    if f.tier == Tier::Sure {
                        "high"
                    } else {
                        "medium"
                    },
                    &format!("page {pg}: {}", explain(f)),
                    &format!(
                        "\"page\":{pg},\"tier\":\"{}\",\"at\":[{},{},{},{}],\"glyphs\":{}",
                        if f.tier == Tier::Sure {
                            "sure"
                        } else {
                            "check"
                        },
                        num(f.at.x0),
                        num(f.at.y0),
                        num(f.at.x1),
                        num(f.at.y1),
                        f.glyphs
                    ),
                )
            })
            .collect();
        println!(
            "{}",
            cli::json_line(
                path,
                all.is_empty(),
                &findings,
                &format!("{{\"pages\":{}}}", doc.pages.len())
            )
        );
    } else if all.is_empty() {
        println!(
            "{path}: {} page(s), nothing left under covers",
            doc.pages.len()
        );
    } else {
        for (pg, f) in &all {
            let t = if f.tier == Tier::Sure {
                "sure"
            } else {
                "check"
            };
            println!(
                "{path}: page {pg}: {} [{t}] at {},{} - {},{}",
                explain(f),
                num(f.at.x0),
                num(f.at.y0),
                num(f.at.x1),
                num(f.at.y1)
            );
        }
    }
    exit(if all.is_empty() {
        cli::EXIT_OK
    } else {
        cli::EXIT_FAIL
    })
}

fn revdiff(o: Opts) {
    let [old_p, new_p] = o.files.as_slice() else {
        cli::usage_error("revdiff takes two text files: old and new")
    };
    let input = vec![old_p.clone(), new_p.clone()];
    let text = |p: &str| {
        let b = read_or_exit(p, o.json);
        String::from_utf8(b).unwrap_or_else(|_| fail_input(p, o.json, "not UTF-8 text", false))
    };
    let (old, new) = (text(old_p), text(new_p));
    let ranges = revision_diff(&old, &new);
    let f = old_revision_finding(&old, &new);
    if o.json {
        let r: Vec<String> = ranges
            .iter()
            .map(|r| format!("[{},{}]", r.start, r.end))
            .collect();
        let findings: Vec<String> = f
            .iter()
            .map(|f| {
                cli::finding_with(
                    "maskcheck/old-revision",
                    "high",
                    &explain(f),
                    &format!("\"chars\":{},\"ranges\":[{}]", f.glyphs, r.join(",")),
                )
            })
            .collect();
        println!(
            "{}",
            cli::json_line_all(&input, f.is_none(), &findings, "{}")
        );
    } else if let Some(f) = f {
        let r: Vec<String> = ranges
            .iter()
            .map(|r| format!("{}..{}", r.start, r.end))
            .collect();
        println!("{old_p}: {} (bytes {})", explain(&f), r.join(", "));
    } else {
        println!("{old_p}: nothing the newer text lacks");
    }
    exit(if f.is_none() {
        cli::EXIT_OK
    } else {
        cli::EXIT_FAIL
    })
}

fn main() {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        eprintln!("{USAGE}");
        exit(cli::EXIT_USAGE);
    };
    let o = parse(&args[1..]);
    if o.files.iter().any(|f| f == "-") {
        cli::stdin_or_usage(USAGE);
    }
    match cmd.as_str() {
        "image" => image(o),
        "thumb" => thumb(o),
        "pdflog" => pdflog(o),
        "revdiff" => revdiff(o),
        c if c.starts_with("--") => cli::usage_error(format_args!("unknown option '{c}'")),
        c => cli::usage_error(format_args!("unknown command '{c}'")),
    }
}
