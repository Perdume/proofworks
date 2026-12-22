//! `pdftext` command line: text, lines, tables, glyphs and the paint log of
//! pages given as dumps (see the README: a bundle or `dump.py` makes them).
use pdftext::{GlyphMode, Mode, Options, PageText, PaintOp, dump, lines, page, plain, tables};
use std::io::Write;
use std::process::exit;

#[rustfmt::skip] // a byte-for-byte copy of scripts/cli_std.rs (scripts/cli-sync.sh)
#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "pdftext: text out of PDF pages: glyphs, lines, words and table cells (zero dependencies)

usage:
  pdftext text <dump>...                  plain text: one line per text line, pages end with a form feed
  pdftext lines [--json] <dump>           lines with page number, direction, size and box
  pdftext tables [--json] [--mode=auto|lattice|stream] <dump>
                                          tables, as tab-separated rows (merged cells marked) or JSON
  pdftext glyphs <dump>                   every glyph as JSON Lines: page, char, x, y, size, dir, adv
  pdftext segments <dump>                 straight pieces of painted paths as JSON Lines (ruling lines)
  pdftext paint <dump>                    the paint log as maskcheck reads it (Paint-log JSON)
  pdftext info [--json] <dump>...         per page: glyphs, duplicates removed, unmapped codes, scanned
  pdftext -h | --help                     this text
  pdftext -V | --version                  version

<dump> is a page dump (\"%pdftext-dump 1\", crates/pdftext/README.md); - reads standard input.
Duplicates printed on themselves are dropped; --keep-duplicates keeps them.
--json writes one line per file: {\"input\",\"ok\",\"findings\",...} (CLI.md); a file that cannot
be read is {\"input\",\"ok\":false,\"error\"}. Findings: unmapped codes, scanned pages (low).

exit status: 0 read, 1 a file is not a dump, 2 usage or I/O error
";

fn read_pages(path: &str) -> Result<Vec<pdftext::PageInput>, String> {
    let data = if path == "-" {
        cli::read_stdin(USAGE)
    } else {
        std::fs::read(path).unwrap_or_else(|e| cli::fatal(format_args!("{path}: {e}")))
    };
    dump::read(&data).map_err(|e| e.to_string())
}

fn f(v: f32) -> String {
    let r = (v as f64 * 1000.0).round() / 1000.0;
    if r == 0.0 { "0".into() } else { format!("{r}") }
}

fn bbox(b: &pdftext::BBox) -> String {
    format!("[{},{},{},{}]", f(b.x0), f(b.y0), f(b.x1), f(b.y1))
}

fn findings(pages: &[PageText]) -> Vec<String> {
    let mut out = Vec::new();
    let un: u32 = pages.iter().map(|p| p.unmapped).sum();
    if un > 0 {
        out.push(cli::finding_with(
            "pdftext/unmapped",
            "low",
            &format!(
                "{un} codes have no Unicode (a font without ToUnicode): left out, not guessed"
            ),
            &format!("\"count\":{un}"),
        ));
    }
    let sc: Vec<String> = pages
        .iter()
        .enumerate()
        .filter(|(_, p)| p.scanned)
        .map(|(i, _)| (i + 1).to_string())
        .collect();
    if !sc.is_empty() {
        out.push(cli::finding_with(
            "pdftext/scanned",
            "low",
            &format!("pages with images and no text (scans): {}", sc.join(", ")),
            &format!("\"pages\":[{}]", sc.join(",")),
        ));
    }
    if pages.iter().any(|p| p.truncated) {
        out.push(cli::finding_json(
            "pdftext/truncated",
            "medium",
            "a page hit a size limit and was read only in part",
        ));
    }
    out
}

fn main() {
    cli::std_flags(USAGE);
    let (flags, ops) = cli::flags_and_operands(&[
        "--json",
        "--keep-duplicates",
        "--mode=auto",
        "--mode=lattice",
        "--mode=stream",
    ]);
    let json = flags.iter().any(|f| f == "--json");
    let mode = if flags.iter().any(|f| f == "--mode=lattice") {
        Mode::Lattice
    } else if flags.iter().any(|f| f == "--mode=stream") {
        Mode::Stream
    } else {
        Mode::Auto
    };
    let Some((cmd, files)) = ops.split_first() else {
        cli::usage_error("missing command");
    };
    let files: Vec<String> = if files.is_empty() {
        cli::stdin_or_usage(USAGE);
        vec!["-".into()]
    } else {
        files.to_vec()
    };
    let mut opts = Options {
        dedupe: !flags.iter().any(|f| f == "--keep-duplicates"),
        ..Options::default()
    };
    let stdout = std::io::stdout();
    let mut w = std::io::BufWriter::new(stdout.lock());
    let mut status = cli::EXIT_OK;
    match cmd.as_str() {
        "text" | "lines" | "tables" | "glyphs" | "segments" | "paint" | "info" => {}
        other => cli::usage_error(format_args!("unknown command '{other}'")),
    }
    if matches!(
        cmd.as_str(),
        "lines" | "tables" | "glyphs" | "segments" | "paint"
    ) && files.len() != 1
    {
        cli::usage_error(format_args!("{cmd} takes one dump"));
    }
    if cmd == "paint" {
        opts.paint_log = true;
    }
    for path in &files {
        let pages = match read_pages(path) {
            Ok(p) => p,
            Err(e) => {
                status = cli::EXIT_FAIL;
                if json {
                    let _ = writeln!(
                        w,
                        "{{\"input\":{},\"ok\":false,\"error\":{}}}",
                        cli::json_str(path),
                        cli::json_str(&e)
                    );
                } else {
                    eprintln!("{}: {path}: {e}", cli::NAME);
                }
                continue;
            }
        };
        let texts: Vec<PageText> = pages.iter().map(|p| page(p, &opts)).collect();
        match cmd.as_str() {
            "text" => {
                let _ = w.write_all(plain(&texts).as_bytes());
            }
            "info" => {
                if json {
                    let pj: Vec<String> = texts
                        .iter()
                        .enumerate()
                        .map(|(i, t)| {
                            format!(
                                "{{\"page\":{},\"glyphs\":{},\"removed_duplicates\":{},\"unmapped\":{},\"scanned\":{},\"images\":{},\"image_cover\":{},\"segments\":{},\"truncated\":{}}}",
                                i + 1,
                                t.glyphs.len(),
                                t.removed_duplicates,
                                t.unmapped,
                                t.scanned,
                                t.images,
                                f(t.image_cover),
                                t.segments.len(),
                                t.truncated
                            )
                        })
                        .collect();
                    let _ = writeln!(
                        w,
                        "{}",
                        cli::json_line(
                            path,
                            true,
                            &findings(&texts),
                            &format!("{{\"pages\":[{}]}}", pj.join(","))
                        )
                    );
                } else {
                    for (i, t) in texts.iter().enumerate() {
                        let _ = writeln!(
                            w,
                            "{path}\tpage {}\tglyphs {}\tduplicates {}\tunmapped {}\timages {}\tsegments {}{}{}",
                            i + 1,
                            t.glyphs.len(),
                            t.removed_duplicates,
                            t.unmapped,
                            t.images,
                            t.segments.len(),
                            if t.scanned { "\tscanned" } else { "" },
                            if t.truncated { "\ttruncated" } else { "" }
                        );
                    }
                }
            }
            "lines" => {
                if json {
                    let mut ls = Vec::new();
                    for (i, t) in texts.iter().enumerate() {
                        for l in lines(t) {
                            ls.push(format!(
                                "{{\"page\":{},\"text\":{},\"dir\":{},\"size\":{},\"bbox\":{}}}",
                                i + 1,
                                cli::json_str(&l.text),
                                l.dir,
                                f(l.size),
                                bbox(&l.bbox)
                            ));
                        }
                    }
                    let _ = writeln!(
                        w,
                        "{}",
                        cli::json_line(
                            path,
                            true,
                            &findings(&texts),
                            &format!("{{\"lines\":[{}]}}", ls.join(","))
                        )
                    );
                } else {
                    for (i, t) in texts.iter().enumerate() {
                        for l in lines(t) {
                            let _ = writeln!(w, "{}\t{}", i + 1, l.text);
                        }
                    }
                }
            }
            "tables" => {
                let mut tj = Vec::new();
                for (i, t) in texts.iter().enumerate() {
                    for tb in tables(t, mode) {
                        let mode = if tb.mode == Mode::Lattice {
                            "lattice"
                        } else {
                            "stream"
                        };
                        if json {
                            let rows: Vec<String> = tb
                                .rows
                                .iter()
                                .map(|r| {
                                    let cs: Vec<String> = r
                                        .iter()
                                        .map(|c| {
                                            if c.row_span == 1 && c.col_span == 1 {
                                                cli::json_str(&c.text)
                                            } else {
                                                format!(
                                                    "{{\"text\":{},\"rows\":{},\"cols\":{}}}",
                                                    cli::json_str(&c.text),
                                                    c.row_span,
                                                    c.col_span
                                                )
                                            }
                                        })
                                        .collect();
                                    format!("[{}]", cs.join(","))
                                })
                                .collect();
                            tj.push(format!(
                                "{{\"page\":{},\"mode\":\"{mode}\",\"bbox\":{},\"rows\":[{}]}}",
                                i + 1,
                                bbox(&tb.bbox),
                                rows.join(",")
                            ));
                        } else {
                            let _ = writeln!(
                                w,
                                "# page {} {mode} table, {} rows",
                                i + 1,
                                tb.rows.len()
                            );
                            for r in &tb.rows {
                                let cs: Vec<String> = r
                                    .iter()
                                    .map(|c| {
                                        let t = c.text.replace(['\t', '\n'], " ");
                                        if c.row_span == 0 {
                                            "<".into()
                                        } else if c.row_span > 1 || c.col_span > 1 {
                                            format!("{t} [{}x{}]", c.row_span, c.col_span)
                                        } else {
                                            t
                                        }
                                    })
                                    .collect();
                                let _ = writeln!(w, "{}", cs.join("\t"));
                            }
                        }
                    }
                }
                if json {
                    let _ = writeln!(
                        w,
                        "{}",
                        cli::json_line(
                            path,
                            true,
                            &findings(&texts),
                            &format!("{{\"tables\":[{}]}}", tj.join(","))
                        )
                    );
                }
            }
            "glyphs" => {
                for (i, t) in texts.iter().enumerate() {
                    for g in &t.glyphs {
                        let _ = writeln!(
                            w,
                            "{{\"page\":{},\"ch\":{},\"x\":{},\"y\":{},\"size\":{},\"dir\":{},\"adv\":{}}}",
                            i + 1,
                            cli::json_str(&g.ch.to_string()),
                            f(g.x),
                            f(g.y),
                            f(g.size),
                            g.dir,
                            f(g.adv)
                        );
                    }
                }
            }
            "segments" => {
                for (i, t) in texts.iter().enumerate() {
                    for s in &t.segments {
                        let _ = writeln!(
                            w,
                            "{{\"page\":{},\"x0\":{},\"y0\":{},\"x1\":{},\"y1\":{},\"stroke\":{}}}",
                            i + 1,
                            f(s.x0),
                            f(s.y0),
                            f(s.x1),
                            f(s.y1),
                            s.stroke
                        );
                    }
                }
            }
            "paint" => {
                let mut ps = Vec::new();
                let mut img_id = 0u32;
                for t in &texts {
                    let mb = t.media_box;
                    let area = ((mb[2] - mb[0]) * (mb[3] - mb[1])).abs();
                    let ops: Vec<String> = t
                        .paint
                        .iter()
                        .map(|o| match o {
                            PaintOp::Glyph { bbox: b, glyph_index, mode } => format!(
                                "{{\"op\":\"glyph\",\"bbox\":{},\"invisible\":{},\"index\":{}}}",
                                bbox(b),
                                *mode == GlyphMode::Invisible,
                                glyph_index.map_or("null".into(), |i| i.to_string())
                            ),
                            PaintOp::Fill { bbox: b, alpha, normal_blend, neutral, rect } => format!(
                                "{{\"op\":\"fill\",\"bbox\":{},\"alpha\":{},\"normal\":{normal_blend},\"neutral\":{neutral},\"rect\":{rect}}}",
                                bbox(b),
                                f(*alpha)
                            ),
                            PaintOp::Image { bbox: b, w: iw, h: ih, name, form_path } => {
                                // id: the image's number in this file, for the caller's
                                // pixel callback (maskcheck's "images" tiles)
                                img_id += 1;
                                format!(
                                    "{{\"op\":\"image\",\"bbox\":{},\"id\":{},\"w\":{iw},\"h\":{ih},\"name\":{},\"form_path\":[{}]}}",
                                    bbox(b),
                                    img_id - 1,
                                    cli::json_bytes(name),
                                    form_path.iter().map(|n| cli::json_bytes(n)).collect::<Vec<_>>().join(",")
                                )
                            }
                        })
                        .collect();
                    ps.push(format!(
                        "{{\"area\":{},\"ops\":[{}]}}",
                        f(area),
                        ops.join(",")
                    ));
                }
                let _ = writeln!(w, "{{\"pages\":[{}]}}", ps.join(",\n"));
            }
            _ => unreachable!(),
        }
    }
    let _ = w.flush();
    exit(status);
}
