//! `pdfpages` command line: page info, merge/split/pick/turn, photos to PDF,
//! pictures, content and streams, revisions.
use pdfpages::{Doc, Fit, Image, ImageOpts, Obj, Orient, Paper};
use std::io::Write;
use std::process::exit;

#[rustfmt::skip] // a byte-for-byte copy of scripts/cli_std.rs (scripts/cli-sync.sh)
#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "pdfpages: PDF pages without drawing them: merge, split, pick, turn; photos to PDF (zero dependencies)

usage:
  pdfpages info [--json] <pdf>          pages, version, and each page's size and turn
  pdfpages pick <out> <spec>...         write the picked pages of one or more PDFs, in order
      <spec> = <file>[:<pages>][@<turn>]   pages 1-based: 1-3,5,8- (default: all);
                                          turn clockwise: 90, 180, 270, -90 (added to each page's own)
  pdfpages split <pdf> <prefix>         one file per page: <prefix>-001.pdf, <prefix>-002.pdf, ...
  pdfpages photos [options] <out> <image>[@<orientation>]...
                                        JPEG/PNG files as pages, not re-encoded
      --paper=a4|letter|original|<w>x<h>   (<w>x<h> in mm; default a4)
      --margin=<mm>                     (default 0)
      --fit=contain|cover               (default contain)
      --orient=auto|portrait|landscape  (default auto)
      @<orientation>                    EXIF orientation 1-8 of that file (default 1)
  pdfpages probe <image>                whether photos takes the file as it is, and its facts
  pdfpages images [--json] <pdf>        image XObjects: object, size, filters, pages, drawn size
  pdfpages replace <in> <out> <obj>=<image>...
                                        save with those image streams replaced by JPEG/PNG files
  pdfpages contents <pdf> <page>        page's content stream, decoded (page 1-based)
  pdfpages stream [--raw] <pdf> <obj>   stream object's data, decoded (or as stored)
  pdfpages object <pdf> <obj>           object as PDF syntax (a stream: its dictionary)
  pdfpages page <pdf> <page>            page dictionary with inherited entries filled in
  pdfpages revisions [--json] <pdf>     incremental-save revisions, oldest first: end offset, kind
  pdfpages -h | --help                  this text
  pdfpages -V | --version               version

<out> may be - for stdout.
--json writes one line per file: {\"input\",\"ok\",\"findings\",...} (CLI.md); a file
that cannot be opened is {\"input\",\"ok\":false,\"error\"}.
exit status: 0 ok, 1 input rejected (not a PDF, encrypted, damaged, picture refused),
2 usage or I/O error";

struct Fail(i32, String);

fn usage_fail(msg: &str) -> Fail {
    Fail(2, format!("{msg}\nTry 'pdfpages --help'."))
}

fn read(path: &str) -> Result<Vec<u8>, Fail> {
    std::fs::read(path).map_err(|e| Fail(2, format!("{path}: {e}")))
}

fn write(path: &str, data: &[u8]) -> Result<(), Fail> {
    let r = if path == "-" {
        std::io::stdout().lock().write_all(data)
    } else {
        std::fs::write(path, data)
    };
    r.map_err(|e| Fail(2, format!("{path}: {e}")))
}

fn open(path: &str) -> Result<Doc, Fail> {
    let b = read(path)?;
    Doc::open(&b).map_err(|e| Fail(1, format!("{path}: {e}")))
}

/// Like [`open`], but under `--json` a file that cannot be read or opened is
/// one `{"input","ok":false,"findings":[],"error"}` line and exit 1 (CLI.md).
fn open_json(path: &str, json: bool) -> Result<Doc, Fail> {
    let b = if json {
        std::fs::read(path).map_err(|e| json_error(path, &e.to_string()))?
    } else {
        read(path)?
    };
    Doc::open(&b).map_err(|e| {
        if json {
            json_error(path, &e.to_string())
        } else {
            Fail(1, format!("{path}: {e}"))
        }
    })
}

fn json_error(path: &str, msg: &str) -> Fail {
    let line = cli::json_line(path, false, &[], &format!("{{\"error\":{}}}", esc(msg)));
    println!("{line}");
    Fail(1, String::new())
}

/// The findings `info`, `images` and `revisions` report for an opened file.
fn doc_findings(d: &Doc) -> Vec<String> {
    let mut f = Vec::new();
    if d.recovered() {
        f.push(cli::finding_json(
            "pdfpages/recovered",
            "medium",
            "cross-reference table damaged or missing: objects were found by scanning the file",
        ));
    }
    f
}

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{7f}' || c == '\u{2028}' || c == '\u{2029}' => {
                o.push_str(&format!("\\u{:04x}", c as u32))
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn num(v: f64) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    let s = format!("{r:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

fn bx(b: &[f64; 4]) -> String {
    b.iter().map(|v| num(*v)).collect::<Vec<_>>().join(" ")
}

fn obj_text(o: &Obj) -> String {
    let mut v = Vec::new();
    pdfpages_write(&mut v, o);
    String::from_utf8_lossy(&v).into_owned()
}

/// PDF syntax for display (the library's writer is internal).
fn pdfpages_write(out: &mut Vec<u8>, o: &Obj) {
    match o {
        Obj::Null => out.extend_from_slice(b"null"),
        Obj::Bool(b) => out.extend_from_slice(if *b { b"true" } else { b"false" }),
        Obj::Int(i) => out.extend_from_slice(i.to_string().as_bytes()),
        Obj::Real(r) => out.extend_from_slice(format!("{r}").as_bytes()),
        Obj::Name(n) => {
            out.push(b'/');
            for &c in n {
                if (0x21..=0x7e).contains(&c) && !b"()<>[]{}/%#".contains(&c) {
                    out.push(c);
                } else {
                    out.extend_from_slice(format!("#{c:02X}").as_bytes());
                }
            }
        }
        Obj::Str(s) => {
            out.push(b'<');
            for c in s {
                out.extend_from_slice(format!("{c:02X}").as_bytes());
            }
            out.push(b'>');
        }
        Obj::Array(a) => {
            out.push(b'[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(b' ');
                }
                pdfpages_write(out, x);
            }
            out.push(b']');
        }
        Obj::Dict(d) | Obj::Stream(d) => {
            out.extend_from_slice(b"<<");
            for (k, v) in d.iter() {
                out.push(b' ');
                pdfpages_write(out, &Obj::Name(k.to_vec()));
                out.push(b' ');
                pdfpages_write(out, v);
            }
            out.extend_from_slice(b" >>");
        }
        Obj::Ref(n, g) => out.extend_from_slice(format!("{n} {g} R").as_bytes()),
    }
}

fn info(args: &[String]) -> Result<(), Fail> {
    let (json, path) = match args {
        [p] => (false, p),
        [j, p] if j == "--json" => (true, p),
        _ => return Err(usage_fail("info: want [--json] <pdf>")),
    };
    let d = open_json(path, json)?;
    let mut o = String::new();
    if json {
        let pages: Vec<String> = (0..d.page_count())
            .map(|i| {
                let p = d.page_info(i);
                format!(
                    "{{\"media_box\":[{}],\"crop_box\":[{}],\"rotate\":{}}}",
                    p.media_box
                        .iter()
                        .map(|v| num(*v))
                        .collect::<Vec<_>>()
                        .join(","),
                    p.crop_box
                        .iter()
                        .map(|v| num(*v))
                        .collect::<Vec<_>>()
                        .join(","),
                    p.rotate
                )
            })
            .collect();
        let report = format!(
            "{{\"version\":{},\"recovered\":{},\"pages\":[{}]}}",
            esc(d.version()),
            d.recovered(),
            pages.join(",")
        );
        o += &cli::json_line(path, true, &doc_findings(&d), &report);
        o.push('\n');
    } else {
        o += &format!(
            "version\t{}\nrecovered\t{}\npages\t{}\n",
            d.version(),
            d.recovered(),
            d.page_count()
        );
        for i in 0..d.page_count() {
            let p = d.page_info(i);
            o += &format!(
                "page {}\t{}\t{}\t{}\n",
                i + 1,
                p.rotate,
                bx(&p.media_box),
                bx(&p.crop_box)
            );
        }
    }
    write("-", o.as_bytes())
}

/// `1-3,5,8-` (1-based) against `n` pages → 0-based indexes.
fn pages_spec(s: &str, n: usize) -> Option<Vec<usize>> {
    let mut v = Vec::new();
    for part in s.split(',') {
        let part = part.trim();
        let (a, b) = match part.split_once('-') {
            Some((a, b)) => (
                if a.is_empty() { 1 } else { a.parse().ok()? },
                if b.is_empty() { n } else { b.parse().ok()? },
            ),
            None => {
                let x: usize = part.parse().ok()?;
                (x, x)
            }
        };
        if a == 0 || b == 0 || a > n || b > n {
            return None;
        }
        if a <= b {
            v.extend(a - 1..b);
        } else {
            v.extend((b - 1..a).rev());
        }
    }
    Some(v)
}

fn pick(args: &[String]) -> Result<(), Fail> {
    let [out, specs @ ..] = args else {
        return Err(usage_fail("pick: want <out> <spec>..."));
    };
    if specs.is_empty() {
        return Err(usage_fail("pick: want <out> <spec>..."));
    }
    let mut docs: Vec<Doc> = Vec::new();
    let mut paths: Vec<String> = Vec::new();
    let mut picks = Vec::new();
    for s in specs {
        let (rest, turn) = match s.rsplit_once('@') {
            Some((r, t)) => (
                r,
                t.parse::<i32>()
                    .map_err(|_| usage_fail(&format!("bad turn in '{s}'")))?,
            ),
            None => (s.as_str(), 0),
        };
        let (file, pages) = match rest.rsplit_once(':') {
            Some((f, p))
                if !p.is_empty()
                    && p.chars()
                        .all(|c| c.is_ascii_digit() || c == '-' || c == ',') =>
            {
                (f, Some(p))
            }
            _ => (rest, None),
        };
        let di = match paths.iter().position(|p| p == file) {
            Some(i) => i,
            None => {
                docs.push(open(file)?);
                paths.push(file.to_string());
                docs.len() - 1
            }
        };
        let n = docs[di].page_count();
        let list = match pages {
            Some(p) => pages_spec(p, n)
                .ok_or_else(|| usage_fail(&format!("bad pages in '{s}' ({n} pages)")))?,
            None => (0..n).collect(),
        };
        for p in list {
            picks.push((di, p, turn));
        }
    }
    let pdf = pdfpages::assemble(&docs, &picks).map_err(|e| Fail(2, e.to_string()))?;
    write(out, &pdf)
}

fn split(args: &[String]) -> Result<(), Fail> {
    let [path, prefix] = args else {
        return Err(usage_fail("split: want <pdf> <prefix>"));
    };
    let d = open(path)?;
    let docs = [d];
    for i in 0..docs[0].page_count() {
        let pdf = pdfpages::assemble(&docs, &[(0, i, 0)]).map_err(|e| Fail(2, e.to_string()))?;
        write(&format!("{prefix}-{:03}.pdf", i + 1), &pdf)?;
    }
    Ok(())
}

fn photos(args: &[String]) -> Result<(), Fail> {
    let mut opts = ImageOpts::default();
    let mut ops: Vec<&String> = Vec::new();
    for a in args {
        if let Some(v) = a.strip_prefix("--paper=") {
            opts.paper = match v {
                "a4" => Paper::A4,
                "letter" => Paper::Letter,
                "original" => Paper::Original,
                _ => {
                    let (w, h) = v
                        .split_once('x')
                        .ok_or_else(|| usage_fail("--paper: a4, letter, original or <w>x<h>"))?;
                    let w: f64 = w.parse().map_err(|_| usage_fail("--paper: bad width"))?;
                    let h: f64 = h.parse().map_err(|_| usage_fail("--paper: bad height"))?;
                    Paper::Custom(w * pdfpages::PT_PER_MM, h * pdfpages::PT_PER_MM)
                }
            }
        } else if let Some(v) = a.strip_prefix("--margin=") {
            let mm: f64 = v
                .parse()
                .map_err(|_| usage_fail("--margin: a number of mm"))?;
            opts.margin = mm * pdfpages::PT_PER_MM;
        } else if let Some(v) = a.strip_prefix("--fit=") {
            opts.fit = match v {
                "contain" => Fit::Contain,
                "cover" => Fit::Cover,
                _ => return Err(usage_fail("--fit: contain or cover")),
            }
        } else if let Some(v) = a.strip_prefix("--orient=") {
            opts.orient = match v {
                "auto" => Orient::Auto,
                "portrait" => Orient::Portrait,
                "landscape" => Orient::Landscape,
                _ => return Err(usage_fail("--orient: auto, portrait or landscape")),
            }
        } else if a.starts_with("--") {
            return Err(usage_fail(&format!("unknown option '{a}'")));
        } else {
            ops.push(a);
        }
    }
    let [out, files @ ..] = ops.as_slice() else {
        return Err(usage_fail("photos: want <out> <image>..."));
    };
    if files.is_empty() {
        return Err(usage_fail("photos: want <out> <image>..."));
    }
    let mut data = Vec::new();
    let mut orients = Vec::new();
    for f in files {
        let (path, o) = match f.rsplit_once('@') {
            Some((p, o))
                if o.len() == 1 && ('1'..='8').contains(&o.chars().next().unwrap_or('0')) =>
            {
                (p, o.parse::<u8>().unwrap_or(1))
            }
            _ => (f.as_str(), 1),
        };
        data.push(read(path)?);
        orients.push(o);
    }
    let images: Vec<Image> = data
        .iter()
        .zip(&orients)
        .map(|(d, &o)| Image {
            data: d,
            orientation: o,
            dpi: None,
        })
        .collect();
    match pdfpages::images_to_pdf(&images, &opts) {
        Ok(pdf) => write(out, &pdf),
        Err(e) => Err(Fail(
            1,
            format!(
                "{}: refused ({})",
                files[e.index.min(files.len() - 1)],
                e.why.id()
            ),
        )),
    }
}

fn probe(args: &[String]) -> Result<(), Fail> {
    let [path] = args else {
        return Err(usage_fail("probe: want <image>"));
    };
    let d = read(path)?;
    match pdfpages::probe(&d) {
        Ok(f) => write(
            "-",
            format!(
                "{{\"input\":{},\"ok\":true,\"format\":\"{}\",\"width\":{},\"height\":{},\"bpc\":{},\"color\":\"{}\",\"adobe\":{}}}\n",
                esc(path), f.format, f.width, f.height, f.bpc, f.color.name(), f.adobe
            )
            .as_bytes(),
        ),
        Err(r) => {
            write("-", format!("{{\"input\":{},\"ok\":false,\"error\":\"{}\"}}\n", esc(path), r.id()).as_bytes())?;
            Err(Fail(1, String::new()))
        }
    }
}

fn images(args: &[String]) -> Result<(), Fail> {
    let (json, path) = match args {
        [p] => (false, p),
        [j, p] if j == "--json" => (true, p),
        _ => return Err(usage_fail("images: want [--json] <pdf>")),
    };
    let d = open_json(path, json)?;
    let mut o = String::new();
    let mut list = Vec::new();
    for im in d.images() {
        let filters: Vec<String> = im
            .filters
            .iter()
            .map(|f| String::from_utf8_lossy(f).into_owned())
            .collect();
        if json {
            let placed: Vec<String> = im
                .placed
                .iter()
                .map(|p| format!("[{},{},{}]", p.page + 1, num(p.width), num(p.height)))
                .collect();
            list.push(format!(
                "{{\"obj\":{},\"width\":{},\"height\":{},\"bpc\":{},\"color_space\":{},\"filters\":[{}],\"smask\":{},\"image_mask\":{},\"length\":{},\"pages\":[{}],\"placed\":[{}]}}",
                im.obj,
                im.width,
                im.height,
                im.bpc,
                esc(&obj_text(&im.color_space)),
                filters.iter().map(|f| esc(f)).collect::<Vec<_>>().join(","),
                im.smask.map_or("null".into(), |s| s.to_string()),
                im.image_mask,
                im.length,
                im.pages
                    .iter()
                    .map(|p| (p + 1).to_string())
                    .collect::<Vec<_>>()
                    .join(","),
                placed.join(",")
            ));
        } else {
            o += &format!(
                "{}\t{}x{}\t{}\t{}\t{}\tpages {}\n",
                im.obj,
                im.width,
                im.height,
                im.bpc,
                obj_text(&im.color_space),
                filters.join(","),
                im.pages
                    .iter()
                    .map(|p| (p + 1).to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            );
        }
    }
    if json {
        let report = format!("{{\"images\":[{}]}}", list.join(","));
        o += &cli::json_line(path, true, &doc_findings(&d), &report);
        o.push('\n');
    }
    write("-", o.as_bytes())
}

fn replace(args: &[String]) -> Result<(), Fail> {
    let [input, out, reps @ ..] = args else {
        return Err(usage_fail("replace: want <in> <out> <obj>=<image>..."));
    };
    let d = open(input)?;
    let mut list = Vec::new();
    for r in reps {
        let (n, f) = r
            .split_once('=')
            .ok_or_else(|| usage_fail("replace: want <obj>=<image>"))?;
        let n: u32 = n
            .parse()
            .map_err(|_| usage_fail("replace: bad object number"))?;
        let data = read(f)?;
        let (entries, bytes) = pdfpages::image_stream(&data)
            .map_err(|e| Fail(1, format!("{f}: refused ({})", e.id())))?;
        list.push((n, entries, bytes));
    }
    let pdf = d
        .assemble_with_replacements(&list)
        .map_err(|e| Fail(1, e.to_string()))?;
    write(out, &pdf)
}

fn page_index(d: &Doc, s: &str) -> Result<usize, Fail> {
    match s.parse::<usize>() {
        Ok(p) if p >= 1 && p <= d.page_count() => Ok(p - 1),
        _ => Err(usage_fail(&format!("page must be 1..{}", d.page_count()))),
    }
}

fn contents(args: &[String]) -> Result<(), Fail> {
    let [path, page] = args else {
        return Err(usage_fail("contents: want <pdf> <page>"));
    };
    let d = open(path)?;
    let p = page_index(&d, page)?;
    let c = d.page_contents(p).map_err(|e| Fail(1, e.to_string()))?;
    write("-", &c)
}

fn stream(args: &[String]) -> Result<(), Fail> {
    let (raw, path, obj) = match args {
        [p, o] => (false, p, o),
        [r, p, o] if r == "--raw" => (true, p, o),
        _ => return Err(usage_fail("stream: want [--raw] <pdf> <obj>")),
    };
    let d = open(path)?;
    let n: u32 = obj
        .parse()
        .map_err(|_| usage_fail("stream: bad object number"))?;
    let data = if raw {
        d.stream_raw(n)
            .map(<[u8]>::to_vec)
            .ok_or_else(|| Fail(1, format!("{n}: not a stream")))?
    } else {
        d.stream_decoded(n)
            .map_err(|e| Fail(1, format!("{n}: {e}")))?
    };
    write("-", &data)
}

fn object(args: &[String]) -> Result<(), Fail> {
    let [path, obj] = args else {
        return Err(usage_fail("object: want <pdf> <obj>"));
    };
    let d = open(path)?;
    let n: u32 = obj
        .parse()
        .map_err(|_| usage_fail("object: bad object number"))?;
    let o = d
        .get(n)
        .ok_or_else(|| Fail(1, format!("{n}: no such object")))?;
    write("-", format!("{}\n", obj_text(o)).as_bytes())
}

fn page(args: &[String]) -> Result<(), Fail> {
    let [path, page] = args else {
        return Err(usage_fail("page: want <pdf> <page>"));
    };
    let d = open(path)?;
    let p = page_index(&d, page)?;
    write(
        "-",
        format!("{}\n", obj_text(&Obj::Dict(d.page_dict(p)))).as_bytes(),
    )
}

fn revisions(args: &[String]) -> Result<(), Fail> {
    let (json, path) = match args {
        [p] => (false, p),
        [j, p] if j == "--json" => (true, p),
        _ => return Err(usage_fail("revisions: want [--json] <pdf>")),
    };
    let b = if json {
        std::fs::read(path).map_err(|e| json_error(path, &e.to_string()))?
    } else {
        read(path)?
    };
    let mut o = String::new();
    let mut list = Vec::new();
    let revs = pdfpages::revisions(&b);
    for (i, r) in revs.iter().enumerate() {
        let kind = match r.xref_kind {
            pdfpages::XrefKind::Table => "table",
            pdfpages::XrefKind::Stream => "stream",
            pdfpages::XrefKind::Hybrid => "hybrid",
        };
        let opens = Doc::open(&b[..r.end]);
        if json {
            list.push(format!(
                "{{\"revision\":{},\"end\":{},\"startxref\":{},\"xref\":\"{}\",\"prev\":{},\"pages\":{}}}",
                i + 1,
                r.end,
                r.startxref,
                kind,
                r.prev.map_or("null".into(), |p| p.to_string()),
                opens
                    .as_ref()
                    .map_or("null".into(), |d| d.page_count().to_string())
            ));
        } else {
            o += &format!(
                "{}\t{}\t{}\t{}\n",
                i + 1,
                r.end,
                kind,
                opens.map_or_else(|e| e.to_string(), |d| format!("{} pages", d.page_count()))
            );
        }
    }
    let mut findings = Vec::new();
    if revs.is_empty() {
        // No startxref chain: either not a PDF at all, or one whose end is
        // damaged and that opens only by scanning.
        if let Err(e) = Doc::open(&b) {
            return Err(if json {
                json_error(path, &e.to_string())
            } else {
                Fail(1, format!("{path}: {e}"))
            });
        }
        let msg = "no intact startxref chain: the file opens only by scanning (damaged or cut off)";
        if !json {
            eprintln!("pdfpages: {path}: {msg}");
        }
        findings.push(cli::finding_json("pdfpages/no-revisions", "medium", msg));
    }
    if json {
        let report = format!("{{\"revisions\":[{}]}}", list.join(","));
        o += &cli::json_line(path, true, &findings, &report);
        o.push('\n');
    }
    write("-", o.as_bytes())
}

fn main() {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        eprintln!("{USAGE}");
        exit(2);
    };
    let rest = &args[1..];
    let r = match cmd.as_str() {
        "info" => info(rest),
        "pick" => pick(rest),
        "split" => split(rest),
        "photos" => photos(rest),
        "probe" => probe(rest),
        "images" => images(rest),
        "replace" => replace(rest),
        "contents" => contents(rest),
        "stream" => stream(rest),
        "object" => object(rest),
        "page" => page(rest),
        "revisions" => revisions(rest),
        c if c.starts_with("--") => Err(usage_fail(&format!("unknown option '{c}'"))),
        c => Err(usage_fail(&format!("unknown command '{c}'"))),
    };
    if let Err(Fail(code, msg)) = r {
        if !msg.is_empty() {
            eprintln!("pdfpages: {msg}");
        }
        exit(code);
    }
}
