//! `pdfmerge` command line.
use pdfmerge::{Error, Pick, SplitBy, info, json, merge, merged_name, select, split, zip_parts};
use std::process::ExitCode;

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "pdfmerge: merge and split PDF pages without uploading them anywhere

usage:
  pdfmerge info <file.pdf>... [--json]
        pages of each file: size, orientation, turn
  pdfmerge merge -o <out.pdf> <file.pdf> [--pages <list>] [--rotate <deg>] [<file.pdf> ...]
        one PDF of the chosen pages in order; --pages and --rotate apply to the file before them
  pdfmerge split <file.pdf> [--pages <list>] [--rotate <deg>] [...] (--every <n> | --ranges <list> | --single)
                 [-o <out.zip>] [--base <name>] [--mtime <seconds>]
        cut the pages into parts and write a ZIP of PDFs named <base> (1-3쪽).pdf;
        --mtime stamps the members with that wall-clock time (default: now, UTC)
  pdfmerge -h | --help        this text
  pdfmerge -V | --version     version

options for merge and split:
  --plan <cards>  the page list directly, as file:page[@turn] items (1-based), e.g. 1:1,2:3@90,1:2-4
  --json          print what was written as one JSON object ('ok', 'output', then the report)

A file named - is standard input; after -- every argument is a file name.
info --json writes JSON Lines: one object per file with 'input', 'ok', and the pages or 'error'.

page lists: 1-3, 5, 8-   (8- runs to the last page, 5-3 runs backwards, ~ works as -)
split --ranges: one part per item, e.g. \"1-3, 4-6, 7-\"

exit status: 0 ok, 1 a PDF was refused (encrypted, damaged, not a PDF) or a page list
does not fit, 2 usage or I/O error";

/// Why a command stopped: a usage error (exit 2 with a --help hint), an
/// I/O failure (exit 2), or a refused PDF or page list (exit 1).
enum Fail {
    Usage(String),
    Io(String),
    Refused(String),
}
impl From<Error> for Fail {
    fn from(e: Error) -> Self {
        match e {
            Error::Usage(s) => Fail::Usage(s),
            e => Fail::Refused(e.to_string()),
        }
    }
}
fn usage(s: impl Into<String>) -> Fail {
    Fail::Usage(s.into())
}

fn read(path: &str) -> Result<Vec<u8>, Fail> {
    if path == "-" {
        return Ok(cli::read_stdin(USAGE));
    }
    std::fs::read(path).map_err(|e| Fail::Io(format!("{path}: {e}")))
}

fn write(path: &str, data: &[u8]) -> Result<(), Fail> {
    std::fs::write(path, data).map_err(|e| Fail::Io(format!("{path}: {e}")))
}

fn orientation(w: f64, h: f64, rot: u16) -> &'static str {
    let (w, h) = if rot % 180 == 90 { (h, w) } else { (w, h) };
    if (w - h).abs() < 0.5 {
        "square"
    } else if w > h {
        "landscape"
    } else {
        "portrait"
    }
}

/// `{"input":..,"ok":..,` in front of a report object's own fields.
fn with_input(input: &str, ok: bool, report: &str) -> String {
    format!(
        "{{\"input\":{},\"ok\":{ok},{}",
        json::string(input),
        report.strip_prefix('{').unwrap_or(report)
    )
}

fn cmd_info(args: &[String]) -> Result<u8, Fail> {
    let mut as_json = false;
    let mut files: Vec<&String> = Vec::new();
    let mut rest = false;
    for a in args {
        if rest {
            files.push(a);
        } else if a == "--" {
            rest = true;
        } else if a == "--json" {
            as_json = true;
        } else if a.starts_with('-') && a.len() > 1 {
            return Err(usage(format!("unknown option '{a}'")));
        } else {
            files.push(a);
        }
    }
    if files.is_empty() {
        return Err(usage("info: no files"));
    }
    let mut status = 0;
    for (k, f) in files.iter().enumerate() {
        let b = read(f)?;
        match info(&b) {
            Ok(i) if as_json => println!("{}", with_input(f, true, &json::info(&i))),
            Ok(i) => {
                println!(
                    "{f}: {} pages, PDF {}{}",
                    i.pages.len(),
                    i.version,
                    if i.recovered {
                        ", read by scanning (cross-reference data damaged)"
                    } else {
                        ""
                    }
                );
                for (n, p) in i.pages.iter().enumerate() {
                    let (w, h) = (p.crop_box[2] - p.crop_box[0], p.crop_box[3] - p.crop_box[1]);
                    println!(
                        "  {:>4}  {:>7.1} x {:<7.1} pt  {:>3}°  {}",
                        n + 1,
                        w,
                        h,
                        p.rotate,
                        orientation(w, h, p.rotate)
                    );
                }
            }
            Err(e) => {
                status = 1;
                if as_json {
                    println!("{}", with_input(f, false, &json::pdf_error(&e, k)));
                } else {
                    eprintln!("{f}: {e}");
                }
            }
        }
    }
    Ok(status)
}

struct Plan {
    paths: Vec<String>,
    files: Vec<Vec<u8>>,
    picks: Vec<Pick>,
    out: Option<String>,
    json: bool,
    split: Option<SplitBy>,
    base: Option<String>,
    mtime: Option<u64>,
}

fn parse_plan(text: &str, files: &[Vec<u8>]) -> Result<Vec<Pick>, Fail> {
    let mut picks = Vec::new();
    for item in text.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let (fp, turn) = match item.split_once('@') {
            Some((a, t)) => (
                a,
                t.trim()
                    .parse::<i32>()
                    .map_err(|_| usage(format!("--plan: bad turn in {item:?}")))?,
            ),
            None => (item, 0),
        };
        let (f, pages) = fp
            .split_once(':')
            .ok_or_else(|| usage(format!("--plan: {item:?} is not file:page")))?;
        let f: usize = f
            .trim()
            .parse()
            .map_err(|_| usage(format!("--plan: bad file in {item:?}")))?;
        if f == 0 || f > files.len() {
            return Err(usage(format!("--plan: there is no file {f}")));
        }
        let n = info(&files[f - 1])
            .map_err(|err| Fail::from(Error::Pdf { file: f - 1, err }))?
            .pages
            .len();
        for page in select(pages, n).map_err(Error::Range)? {
            picks.push(Pick {
                file: f - 1,
                page,
                rotate: turn,
            });
        }
    }
    Ok(picks)
}

fn parse_args(args: &[String], splitting: bool) -> Result<Plan, Fail> {
    let mut p = Plan {
        paths: vec![],
        files: vec![],
        picks: vec![],
        out: None,
        json: false,
        split: None,
        base: None,
        mtime: None,
    };
    let mut per_file: Vec<(Option<String>, i32)> = Vec::new();
    let mut plan: Option<String> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = |name: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| usage(format!("{name} needs a value")))
        };
        match a.as_str() {
            "-o" | "--output" => p.out = Some(val("-o")?),
            "--json" => p.json = true,
            "--plan" => plan = Some(val("--plan")?),
            "--pages" => {
                let v = val("--pages")?;
                per_file
                    .last_mut()
                    .ok_or_else(|| usage("--pages comes after the file it applies to"))?
                    .0 = Some(v);
            }
            "--rotate" => {
                let v = val("--rotate")?;
                let r: i32 = v
                    .parse()
                    .map_err(|_| usage(format!("--rotate: {v:?} is not a number")))?;
                if r % 90 != 0 {
                    return Err(usage("--rotate takes a multiple of 90"));
                }
                per_file
                    .last_mut()
                    .ok_or_else(|| usage("--rotate comes after the file it applies to"))?
                    .1 = r;
            }
            "--every" if splitting => {
                let v = val("--every")?;
                p.split = Some(SplitBy::Every(
                    v.parse()
                        .ok()
                        .filter(|n| *n > 0)
                        .ok_or_else(|| usage("--every takes a page count of at least 1"))?,
                ));
            }
            "--ranges" if splitting => p.split = Some(SplitBy::Ranges(val("--ranges")?)),
            "--single" if splitting => p.split = Some(SplitBy::Single),
            "--base" if splitting => p.base = Some(val("--base")?),
            "--mtime" if splitting => {
                let v = val("--mtime")?;
                p.mtime = Some(v.parse().map_err(|_| usage("--mtime takes Unix seconds"))?);
            }
            s if s.starts_with('-') && s.len() > 1 => {
                return Err(usage(format!("unknown option {s}")));
            }
            path => {
                p.paths.push(path.to_string());
                p.files.push(read(path)?);
                per_file.push((None, 0));
            }
        }
    }
    if p.files.is_empty() {
        return Err(usage("no input files"));
    }
    if let Some(text) = plan {
        if per_file.iter().any(|(pg, r)| pg.is_some() || *r != 0) {
            return Err(usage("use either --plan or --pages/--rotate"));
        }
        p.picks = parse_plan(&text, &p.files)?;
    } else {
        for (k, (pages, turn)) in per_file.iter().enumerate() {
            let n = info(&p.files[k])
                .map_err(|err| Fail::from(Error::Pdf { file: k, err }))?
                .pages
                .len();
            let sel = select(pages.as_deref().unwrap_or(""), n).map_err(Error::Range)?;
            p.picks.extend(sel.into_iter().map(|page| Pick {
                file: k,
                page,
                rotate: *turn,
            }));
        }
    }
    Ok(p)
}

fn stem(path: &str) -> String {
    pdfmerge::clean_base(path)
}

fn cmd_merge(args: &[String]) -> Result<u8, Fail> {
    let p = parse_args(args, false)?;
    let out = p
        .out
        .clone()
        .ok_or_else(|| usage("merge: -o <out.pdf> is required"))?;
    let refs: Vec<&[u8]> = p.files.iter().map(Vec::as_slice).collect();
    let pdf = merge(&refs, &p.picks)?;
    write(&out, &pdf)?;
    if p.json {
        let names: Vec<&str> = p.paths.iter().map(String::as_str).collect();
        println!(
            "{}",
            json::merged(p.picks.len(), pdf.len(), &merged_name(&names, &p.picks))
        );
    } else {
        println!("{out}: {} pages, {} bytes", p.picks.len(), pdf.len());
    }
    Ok(0)
}

fn cmd_split(args: &[String]) -> Result<u8, Fail> {
    let p = parse_args(args, true)?;
    let how = p
        .split
        .clone()
        .ok_or_else(|| usage("split: give --every <n>, --ranges <list> or --single"))?;
    let base = p.base.clone().unwrap_or_else(|| stem(&p.paths[0]));
    let refs: Vec<&[u8]> = p.files.iter().map(Vec::as_slice).collect();
    let parts = split(&refs, &p.picks, &how, &base)?;
    let mtime = p.mtime.or_else(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .map(|d| d.as_secs())
    });
    let zip = zip_parts(&parts, mtime);
    let out = p
        .out
        .clone()
        .unwrap_or_else(|| format!("{} (나눔).zip", stem(&p.paths[0])));
    write(&out, &zip)?;
    if p.json {
        let report = json::parts(&parts, zip.len());
        println!(
            "{{\"ok\":true,\"output\":{},{}",
            json::string(&out),
            &report[1..]
        );
    } else {
        for x in &parts {
            println!(
                "  {}  ({} pages, {} bytes)",
                x.name,
                x.positions.len(),
                x.pdf.len()
            );
        }
        println!("{out}: {} files, {} bytes", parts.len(), zip.len());
    }
    Ok(0)
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(String::as_str) {
        None => Err(usage("missing command (info, merge or split)")),
        Some("info") => cmd_info(&args[1..]),
        Some("merge") => cmd_merge(&args[1..]),
        Some("split") => cmd_split(&args[1..]),
        Some(other) if other.starts_with('-') => Err(usage(format!("unknown option '{other}'"))),
        Some(other) => Err(usage(format!("unknown command '{other}'"))),
    };
    match r {
        Ok(code) => ExitCode::from(code),
        Err(Fail::Usage(msg)) => cli::usage_error(msg),
        Err(Fail::Io(msg)) => cli::fatal(msg),
        Err(Fail::Refused(msg)) => {
            eprintln!("{}: {msg}", cli::NAME);
            ExitCode::from(1)
        }
    }
}
