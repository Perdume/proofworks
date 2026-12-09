//! `tplfill`: fill a Word or Hangul template from a list of people.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use tplfill::{Images, Parts, Record, Template};

#[path = "../cli_std.rs"]
mod cli;
mod unzip;

const USAGE: &str = "\
tplfill: fill a Word (.docx) or Hangul (.hwpx) template from a list of people

usage:
  tplfill fields TEMPLATE
      List the template's placeholders: {{key}} and {{key:spec}} (even when
      cut across runs), Word MERGEFIELD fields and content controls, Hangul
      click-here fields (누름틀), and pictures whose description is {{key}}.
  tplfill fill TEMPLATE ROSTER.csv OUTDIR
      One file per person in OUTDIR, named by --name (default: 0001.docx ...).
  tplfill combine TEMPLATE ROSTER.csv OUTFILE
      One file with everyone, each person from a new page, for printing.
  tplfill preview TEMPLATE ROSTER.csv [N]
      The filled paragraphs of the first N people (default 3).

  TEMPLATE is a .docx or .hwpx file, or the directory of an unpacked one. The
  files written are ZIP packages with every part stored (uncompressed).
  ROSTER.csv is UTF-8 (a BOM is fine), comma or tab separated, the first line
  holds the column names.

options:
  --name PATTERN    file names for fill, e.g. '{번호}_{이름}' (the extension is added)
  --images DIR      picture files: a picture placeholder {{사진}} takes the file
                    DIR/<value of the 사진 column>
  --json            one JSON line: the fields, or the report of a run (keys the
                    roster lacks, unused columns, empty values) after input, ok
                    and findings
  -h, --help        print this help
  -V, --version     print the version

exit status: 0 everything filled, 1 the template has keys the roster lacks (files
are still written, those placeholders stay as they are), 2 usage or I/O error";

fn read_dir(root: &Path) -> std::io::Result<Parts> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        let mut ents: Vec<_> = std::fs::read_dir(&d)?.collect::<Result<_, _>>()?;
        ents.sort_by_key(|e| e.file_name());
        for e in ents {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                let rel = p.strip_prefix(root).unwrap_or(&p);
                let name = rel.iter().map(|c| c.to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
                out.push((name, std::fs::read(&p)?));
            }
        }
    }
    // the package order the formats expect: mimetype first for Hangul
    out.sort_by(|a, b| (a.0 != "mimetype").cmp(&(b.0 != "mimetype")).then(order(&a.0).cmp(&order(&b.0))));
    Ok(out)
}

fn order(name: &str) -> (u8, String) {
    let rank = match name {
        "mimetype" => 0,
        "[Content_Types].xml" => 1,
        "version.xml" => 2,
        _ => 5,
    };
    (rank, name.to_string())
}

/// Parses CSV text into rows of fields (RFC 4180 quotes; comma or tab).
fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let first = text.lines().next().unwrap_or("");
    let sep = if first.contains('\t') && !first.contains(',') { '\t' } else { ',' };
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    let mut any = false;
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            '"' if field.is_empty() => {
                quoted = true;
                any = true;
            }
            c if c == sep => {
                row.push(std::mem::take(&mut field));
                any = true;
            }
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut field));
                if any || row.iter().any(|f| !f.is_empty()) {
                    rows.push(std::mem::take(&mut row));
                } else {
                    row.clear();
                }
                any = false;
            }
            c => {
                field.push(c);
                any = true;
            }
        }
    }
    if any || !field.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

fn read_roster(path: &str) -> Vec<Record> {
    let bytes = std::fs::read(path).unwrap_or_else(|e| cli::fatal(format_args!("{path}: {e}")));
    let text = String::from_utf8(bytes)
        .unwrap_or_else(|_| cli::fatal(format_args!("{path}: not UTF-8 (save the CSV as UTF-8)")));
    let rows = parse_csv(&text);
    let Some((head, body)) = rows.split_first() else { return Vec::new() };
    let head: Vec<String> = head.iter().map(|h| h.trim().to_string()).collect();
    body.iter()
        .map(|r| {
            let mut m = BTreeMap::new();
            for (i, h) in head.iter().enumerate() {
                if !h.is_empty() {
                    m.insert(h.clone(), r.get(i).cloned().unwrap_or_default());
                }
            }
            m
        })
        .collect()
}

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *t = c;
    }
    let mut c = !0u32;
    for &b in data {
        c = table[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    !c
}

/// A ZIP package with every entry stored (no compression), names in UTF-8.
fn zip_store(parts: &Parts) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    let mut order: Vec<&(String, Vec<u8>)> = parts.iter().collect();
    order.sort_by_key(|p| p.0 != "mimetype");
    for (name, data) in order {
        let off = out.len() as u32;
        let crc = crc32(data);
        let flags: u16 = if name.is_ascii() { 0 } else { 0x0800 };
        let n = name.as_bytes();
        let hdr = |sig: u32, central: bool, buf: &mut Vec<u8>| {
            buf.extend_from_slice(&sig.to_le_bytes());
            if central {
                buf.extend_from_slice(&20u16.to_le_bytes());
            }
            buf.extend_from_slice(&20u16.to_le_bytes());
            buf.extend_from_slice(&flags.to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes()); // stored
            buf.extend_from_slice(&0u16.to_le_bytes()); // time
            buf.extend_from_slice(&0x21u16.to_le_bytes()); // date 1980-01-01
            buf.extend_from_slice(&crc.to_le_bytes());
            buf.extend_from_slice(&(data.len() as u32).to_le_bytes());
            buf.extend_from_slice(&(data.len() as u32).to_le_bytes());
            buf.extend_from_slice(&(n.len() as u16).to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes());
        };
        hdr(0x0403_4b50, false, &mut out);
        out.extend_from_slice(n);
        out.extend_from_slice(data);
        hdr(0x0201_4b50, true, &mut central);
        central.extend_from_slice(&0u16.to_le_bytes()); // comment
        central.extend_from_slice(&0u16.to_le_bytes()); // disk
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central.extend_from_slice(&off.to_le_bytes());
        central.extend_from_slice(n);
    }
    let cd_off = out.len() as u32;
    let count = parts.len() as u16;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn safe_name(s: &str) -> String {
    let mut o: String =
        s.chars()
            .map(|c| {
                if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                    '_'
                } else {
                    c
                }
            })
            .collect();
    o = o.trim().trim_end_matches('.').to_string();
    if o.is_empty() { "_".to_string() } else { o }
}

fn name_for(pattern: Option<&str>, rec: &Record, i: usize) -> String {
    match pattern {
        None => format!("{:04}", i + 1),
        Some(p) => {
            let mut out = String::new();
            let mut rest = p;
            while let Some(a) = rest.find('{') {
                out.push_str(&rest[..a]);
                match rest[a + 1..].find('}') {
                    Some(b) => {
                        let key = &rest[a + 1..a + 1 + b];
                        out.push_str(rec.get(key.trim()).map(String::as_str).unwrap_or(""));
                        rest = &rest[a + 2 + b..];
                    }
                    None => {
                        out.push_str(&rest[a..]);
                        rest = "";
                    }
                }
            }
            out.push_str(rest);
            safe_name(&out)
        }
    }
}

fn images_for(t: &Template, dir: Option<&Path>, rec: &Record) -> Images {
    let mut m = Images::new();
    let Some(dir) = dir else { return m };
    for p in t.placeholders() {
        if p.kind != tplfill::PlaceholderKind::Picture {
            continue;
        }
        if let Some(v) = rec.get(&p.key) {
            if v.trim().is_empty() {
                continue;
            }
            let path = dir.join(v.trim());
            if let Ok(b) = std::fs::read(&path) {
                m.insert(p.key.clone(), b);
            }
        }
    }
    m
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let mut ops = Vec::new();
    let mut name_pat: Option<String> = None;
    let mut img_dir: Option<PathBuf> = None;
    let mut json = false;
    let mut i = 0;
    let mut rest = false;
    while i < raw.len() {
        let s = raw[i].as_str();
        if rest {
            ops.push(s.to_string());
        } else if s == "--" {
            rest = true;
        } else if s == "--name" || s == "--images" {
            let v = raw.get(i + 1).cloned().unwrap_or_else(|| cli::usage_error(format_args!("{s} needs a value")));
            if s == "--name" {
                name_pat = Some(v);
            } else {
                img_dir = Some(PathBuf::from(v));
            }
            i += 1;
        } else if s == "--json" {
            json = true;
        } else {
            cli::reject_option(s);
            ops.push(s.to_string());
        }
        i += 1;
    }
    let Some(cmd) = ops.first().cloned() else { cli::usage_error("missing command") };
    let need = |n: usize| {
        if ops.len() < n {
            cli::usage_error(format_args!("{cmd}: missing operand"));
        }
    };
    let open = |p: &str, inputs: &[String]| -> Template {
        let path = Path::new(p);
        let fail = |msg: String| -> ! {
            if json {
                let line = format!("{{\"error\":{}}}", cli::json_str(&msg));
                println!("{}", cli::json_line_all(inputs, false, &[], &line));
                std::process::exit(1);
            }
            eprintln!("tplfill: {p}: {msg}");
            std::process::exit(if path.exists() { 1 } else { 2 });
        };
        let parts = if path.is_dir() {
            read_dir(path).unwrap_or_else(|e| fail(e.to_string()))
        } else {
            let z = std::fs::read(path).unwrap_or_else(|e| fail(e.to_string()));
            let mut v: Parts = unzip::unzip(&z).unwrap_or_else(|e| fail(e)).into_iter().collect();
            v.sort_by_key(|a| order(&a.0));
            v
        };
        Template::open_any(parts).unwrap_or_else(|e| fail(e.to_string()))
    };
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    match cmd.as_str() {
        "fields" => {
            need(2);
            let inputs = vec![ops[1].clone()];
            let t = open(&ops[1], &inputs);
            let ph = t.placeholders();
            if json {
                let items: Vec<String> = ph
                    .iter()
                    .map(|p| {
                        let locs: Vec<String> = p
                            .locations
                            .iter()
                            .map(|l| {
                                format!(
                                    "{{\"part\":{},\"context\":{}}}",
                                    cli::json_str(&l.part),
                                    cli::json_str(&l.context)
                                )
                            })
                            .collect();
                        format!(
                            "{{\"key\":{},\"spec\":{},\"kind\":\"{}\",\"locations\":[{}]}}",
                            cli::json_str(&p.key),
                            cli::json_str(&p.spec),
                            p.kind.name(),
                            locs.join(",")
                        )
                    })
                    .collect();
                let findings: Vec<String> = t
                    .warnings()
                    .iter()
                    .map(|w| {
                        cli::finding_with(
                            "tplfill/left-as-is",
                            "low",
                            w.msg,
                            &format!("\"part\":{}", cli::json_str(&w.part)),
                        )
                    })
                    .collect();
                let report = format!("{{\"kind\":\"{}\",\"placeholders\":[{}]}}", t.kind().ext(), items.join(","));
                let _ = writeln!(out, "{}", cli::json_line(&ops[1], true, &findings, &report));
            } else {
                for p in &ph {
                    let spec = if p.spec.is_empty() { String::new() } else { format!(":{}", p.spec) };
                    let ctx = p.locations.first().map(|l| l.context.as_str()).unwrap_or("");
                    let _ = writeln!(out, "{}{}\t{}\t{}", p.key, spec, p.kind.name(), ctx);
                }
                for w in t.warnings() {
                    eprintln!("tplfill: {}: {}", w.part, w.msg);
                }
            }
            ExitCode::SUCCESS
        }
        "fill" | "combine" | "preview" => {
            need(3);
            if cmd != "preview" {
                need(4);
            }
            let inputs = vec![ops[1].clone(), ops[2].clone()];
            let t = open(&ops[1], &inputs);
            let recs = read_roster(&ops[2]);
            let rep = t.report(&recs);
            let mut findings: Vec<String> = Vec::new();
            for k in &rep.missing {
                findings.push(cli::finding_with(
                    "tplfill/missing-column",
                    "medium",
                    &format!("the roster has no column {k}: {{{{{k}}}}} is left as it is"),
                    &format!("\"key\":{}", cli::json_str(k)),
                ));
            }
            for k in &rep.unused {
                findings.push(cli::finding_with(
                    "tplfill/unused-column",
                    "low",
                    &format!("the template does not use the column {k}"),
                    &format!("\"key\":{}", cli::json_str(k)),
                ));
            }
            for (row, keys) in &rep.blank {
                // row: the CSV line (the header is line 1)
                findings.push(cli::finding_with(
                    "tplfill/empty-value",
                    "low",
                    &format!("line {}: empty {}", row + 2, keys.join(", ")),
                    &format!("\"line\":{}", row + 2),
                ));
            }
            if !json {
                if !rep.missing.is_empty() {
                    eprintln!("tplfill: keys not in the roster (left as they are): {}", rep.missing.join(", "));
                }
                if !rep.unused.is_empty() {
                    eprintln!("tplfill: columns the template does not use: {}", rep.unused.join(", "));
                }
                if !rep.blank.is_empty() {
                    eprintln!("tplfill: {} people have empty values", rep.blank.len());
                }
            }
            let ok = rep.missing.is_empty();
            let mut bad_images = 0usize;
            let report = match cmd.as_str() {
                "preview" => {
                    let n: usize = ops.get(3).and_then(|s| s.parse().ok()).unwrap_or(3);
                    let mut rows = Vec::new();
                    for (i, r) in recs.iter().take(n).enumerate() {
                        let lines = t.preview(r);
                        if json {
                            let ls: Vec<String> = lines.iter().map(|l| cli::json_str(l)).collect();
                            rows.push(format!("{{\"line\":{},\"paragraphs\":[{}]}}", i + 2, ls.join(",")));
                        } else {
                            let _ = writeln!(out, "# {}", i + 1);
                            for line in lines {
                                let _ = writeln!(out, "{line}");
                            }
                        }
                    }
                    format!(
                        "{{\"kind\":\"{}\",\"people\":{},\"preview\":[{}]}}",
                        t.kind().ext(),
                        recs.len(),
                        rows.join(",")
                    )
                }
                "fill" => {
                    let dir = Path::new(&ops[3]);
                    std::fs::create_dir_all(dir).unwrap_or_else(|e| cli::fatal(format_args!("{}: {e}", ops[3])));
                    let mut used: Vec<String> = Vec::new();
                    for (i, r) in recs.iter().enumerate() {
                        let imgs = images_for(&t, img_dir.as_deref(), r);
                        let f = t.fill(r, &imgs);
                        bad_images += f.bad_images.len();
                        let mut stem = name_for(name_pat.as_deref(), r, i);
                        let base = stem.clone();
                        let mut k = 1;
                        while used.iter().any(|u| u.eq_ignore_ascii_case(&stem)) {
                            k += 1;
                            stem = format!("{base} ({k})");
                        }
                        used.push(stem.clone());
                        let path = dir.join(format!("{stem}.{}", t.kind().ext()));
                        std::fs::write(&path, zip_store(&f.parts))
                            .unwrap_or_else(|e| cli::fatal(format_args!("{}: {e}", path.display())));
                    }
                    if !json {
                        let _ = writeln!(out, "{} files in {}", recs.len(), dir.display());
                    }
                    let files: Vec<String> =
                        used.iter().map(|u| cli::json_str(&format!("{u}.{}", t.kind().ext()))).collect();
                    format!(
                        "{{\"kind\":\"{}\",\"people\":{},\"output\":{},\"files\":[{}]}}",
                        t.kind().ext(),
                        recs.len(),
                        cli::json_str(&ops[3]),
                        files.join(",")
                    )
                }
                _ => {
                    let imgs: Vec<Images> = recs.iter().map(|r| images_for(&t, img_dir.as_deref(), r)).collect();
                    let parts = t.combine(&recs, &imgs);
                    std::fs::write(&ops[3], zip_store(&parts))
                        .unwrap_or_else(|e| cli::fatal(format_args!("{}: {e}", ops[3])));
                    if !json {
                        let _ = writeln!(out, "{} people in {}", recs.len(), ops[3]);
                    }
                    format!(
                        "{{\"kind\":\"{}\",\"people\":{},\"output\":{}}}",
                        t.kind().ext(),
                        recs.len(),
                        cli::json_str(&ops[3])
                    )
                }
            };
            if bad_images > 0 {
                let m =
                    format!("{bad_images} picture files are not PNG, JPEG, GIF or BMP: the template picture is kept");
                if json {
                    findings.push(cli::finding_json("tplfill/bad-picture", "medium", &m));
                } else {
                    eprintln!("tplfill: {m}");
                }
            }
            if json {
                let _ = writeln!(out, "{}", cli::json_line_all(&inputs, ok, &findings, &report));
            }
            if ok { ExitCode::SUCCESS } else { ExitCode::from(1) }
        }
        _ => cli::usage_error(format_args!("unknown command '{cmd}'")),
    }
}
