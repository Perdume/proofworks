//! `photosort`: name photos and videos by when they were taken, find
//! identical copies, and write the organised copies as a ZIP.
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use photosort::bmff::{Need, Src};
use photosort::plan::{self, Folders, Item, Options};
use photosort::probe::{self, Found, When};

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str =
    "photosort - 사진 정리: name photos and videos by when they were taken, find duplicates

usage:
  photosort scan [--zone +HH:MM] PATH...
  photosort plan [OPTIONS] [--json] PATH...
  photosort zip  [OPTIONS] PATH... -o OUT.zip

PATH is a file or a folder (read recursively; hidden files are skipped). The
originals are only read.

scan prints one JSON line per file: photo, video or other, the capture time
and where it came from (EXIF, XMP, QuickTime or mvhd in a video, a time in
the file name, the modified time), camera, SHA-256.

plan prints where every file would go: YYYY-MM-DD_HHMMSS.ext from the local
capture time, _2, _3 for files taken in the same second (by milliseconds,
then original path), files with the same name stem in a folder (Live Photo
HEIC + MOV, raw + JPEG) kept together, one copy of identical files.

zip writes those copies, stored, into OUT.zip with the list 정리 목록.csv
(original, new name, time and its source, camera, SHA-256, result).

options:
  --folders flat|year|month|day  folders for the copies (default month: 2026/03/)
  --keep-identical   copy every identical file instead of one of each
  --zone +HH:MM      zone for times stored in UTC (video mvhd, Pixel PXL_
                     names) and for modified times (default +09:00)
  --json             plan: one JSON line {input, ok, findings, files: [{from,
                     to, why, at, source}], identical: [[paths]], counts}
  -o, --out FILE     zip: the archive to write
  -h, --help         this text;  -V, --version  the version

Similar (not identical) photos are found by the web app, which decodes the
pictures; this command finds byte-for-byte identical files only.

exit status: 0 done; 2 usage error or a file that cannot be read or written.";

enum Fail {
    Io(String),
    Usage(String),
}

struct Opts {
    plan: Options,
    zone: i16,
    json: bool,
    out: Option<String>,
    paths: Vec<String>,
}

fn parse_zone(s: &str) -> Option<i16> {
    photosort::when::parse_offset(s.as_bytes())
}

fn parse(args: &[String]) -> Result<Opts, Fail> {
    let mut o = Opts {
        plan: Options::default(),
        zone: 9 * 60,
        json: false,
        out: None,
        paths: Vec::new(),
    };
    o.plan.near = None;
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        let mut val = || {
            i += 1;
            args.get(i)
                .cloned()
                .ok_or_else(|| Fail::Usage(format!("{a} needs a value")))
        };
        match a.as_str() {
            "--folders" => {
                let v = val()?;
                o.plan.folders = Folders::parse(&v).ok_or_else(|| {
                    Fail::Usage(format!("--folders: '{v}' is not flat, year, month or day"))
                })?;
            }
            "--keep-identical" => o.plan.one_of_identical = false,
            "--zone" => {
                let v = val()?;
                o.zone = parse_zone(&v)
                    .ok_or_else(|| Fail::Usage(format!("--zone: '{v}' is not +HH:MM")))?;
            }
            "--json" => o.json = true,
            "-o" | "--out" => o.out = Some(val()?),
            "--" => {
                o.paths.extend(args[i + 1..].iter().cloned());
                break;
            }
            s if s.starts_with('-') && s.len() > 1 => {
                return Err(Fail::Usage(format!("unknown option '{s}'")));
            }
            _ => o.paths.push(a.clone()),
        }
        i += 1;
    }
    Ok(o)
}

/// Every file under the given paths, with the path shown to the person
/// (`folder/sub/file.jpg` for a folder argument, `file.jpg` for a file).
fn collect(paths: &[String]) -> Result<Vec<(PathBuf, String)>, Fail> {
    fn walk(dir: &Path, rel: &str, out: &mut Vec<(PathBuf, String)>) -> Result<(), Fail> {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .map_err(|e| Fail::Io(format!("{}: {e}", dir.display())))?
            .filter_map(Result::ok)
            .collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let p = e.path();
            let r = format!("{rel}/{name}");
            let ft = e
                .file_type()
                .map_err(|err| Fail::Io(format!("{}: {err}", p.display())))?;
            if ft.is_dir() {
                walk(&p, &r, out)?;
            } else if ft.is_file() || (ft.is_symlink() && p.is_file()) {
                out.push((p, r));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    for a in paths {
        let p = PathBuf::from(a);
        let meta = std::fs::metadata(&p).map_err(|e| Fail::Io(format!("{a}: {e}")))?;
        let name = p
            .canonicalize()
            .ok()
            .and_then(|c| c.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| a.clone());
        if meta.is_dir() {
            walk(&p, &name, &mut out)?;
        } else {
            out.push((p, name));
        }
    }
    Ok(out)
}

struct Scanned {
    found: Found,
    when: Option<When>,
    ext: String,
    sha256: String,
    crc: u32,
    size: u64,
}

/// Probe a file the way the page does (head first, then the ranges asked
/// for) and hash it in 1 MiB chunks.
fn scan(path: &Path, shown: &str, zone: i16) -> Result<Scanned, Fail> {
    let io = |e: std::io::Error| Fail::Io(format!("{}: {e}", path.display()));
    let mut f = File::open(path).map_err(io)?;
    let meta = f.metadata().map_err(io)?;
    let size = meta.len();
    let mtime = meta.modified().ok().and_then(|t| {
        t.duration_since(std::time::UNIX_EPOCH)
            .ok()
            .map(|d| d.as_millis() as i64)
            .or_else(|| {
                std::time::UNIX_EPOCH
                    .duration_since(t)
                    .ok()
                    .map(|d| -(d.as_millis() as i64))
            })
    });
    let first = if size <= probe::WHOLE {
        size
    } else {
        probe::HEAD
    };
    let mut read_at = |off: u64, len: u64| -> Result<Vec<u8>, Fail> {
        let mut b = vec![0u8; len as usize];
        f.seek(SeekFrom::Start(off)).map_err(io)?;
        f.read_exact(&mut b).map_err(io)?;
        Ok(b)
    };
    let mut have: Vec<(u64, Vec<u8>)> = vec![(0, read_at(0, first)?)];
    let found = loop {
        let src = Src {
            size,
            pieces: have.iter().map(|(o, b)| (*o, b.as_slice())).collect(),
        };
        match probe::probe(&src, shown) {
            Ok(found) => break found,
            Err(Need(off, len)) if have.len() < 32 => {
                let b = read_at(off, len)?;
                have.push((off, b));
            }
            Err(_) => return Err(Fail::Io(format!("{}: too many reads", path.display()))),
        }
    };
    drop(have);
    let mut h = photosort::Hasher::new();
    f.seek(SeekFrom::Start(0)).map_err(io)?;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).map_err(io)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    let (sha256, crc, len) = h.finish();
    let when = probe::decide(&found, shown, mtime, zone);
    let ext = probe::out_ext(shown, &found);
    Ok(Scanned {
        found,
        when,
        ext,
        sha256,
        crc,
        size: len,
    })
}

fn run() -> Result<(), Fail> {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        return Err(Fail::Usage("give a command: scan, plan or zip".into()));
    };
    if !matches!(cmd.as_str(), "scan" | "plan" | "zip") {
        if cmd.starts_with('-') {
            return Err(Fail::Usage(format!("unknown option '{cmd}'")));
        }
        return Err(Fail::Usage(format!("unknown command '{cmd}'")));
    }
    let o = parse(&args[1..])?;
    if o.paths.is_empty() {
        return Err(Fail::Usage(format!(
            "{cmd} needs at least one file or folder"
        )));
    }
    if cmd == "zip" && o.out.is_none() {
        return Err(Fail::Usage(
            "give the archive to write with -o OUT.zip".into(),
        ));
    }
    if cmd != "zip" && o.out.is_some() {
        return Err(Fail::Usage("-o is for zip".into()));
    }
    let files = collect(&o.paths)?;
    let mut scanned = Vec::with_capacity(files.len());
    for (p, shown) in &files {
        let s = scan(p, shown, o.zone)?;
        if cmd == "scan" {
            let line = probe::found_json(&s.found, s.when.as_ref(), &s.ext);
            let mut j = String::from("{\"path\":");
            photosort::json::push_str(&mut j, shown);
            println!(
                "{j},\"size\":{},\"sha256\":\"{}\",{}",
                s.size,
                s.sha256,
                &line[1..]
            );
        }
        scanned.push(s);
    }
    if cmd == "scan" {
        return Ok(());
    }
    let items: Vec<Item> = files
        .iter()
        .zip(&scanned)
        .map(|((_, shown), s)| Item {
            path: shown.clone(),
            size: s.size,
            sha256: s.sha256.clone(),
            kind: s.found.kind,
            ext: s.ext.clone(),
            when: s.when,
            keep: None,
            dhash: None,
            pixels: 0,
            camera: probe::camera_text(
                s.found.camera.make.as_ref().or(s.found.video.make.as_ref()),
                s.found
                    .camera
                    .model
                    .as_ref()
                    .or(s.found.video.model.as_ref()),
            ),
        })
        .collect();
    let p = plan::plan(&items, &o.plan);
    if cmd == "plan" {
        if o.json {
            println!(
                "{}",
                cli::json_line_all(&o.paths, true, &[], &plan_report(&items, &p))
            );
            return Ok(());
        }
        let width = items
            .iter()
            .map(|i| i.path.chars().count())
            .max()
            .unwrap_or(0)
            .min(48);
        for (it, pl) in items.iter().zip(&p.items) {
            let pad = width.saturating_sub(it.path.chars().count());
            let to = match (&pl.path, pl.why) {
                (Some(path), _) => format!(
                    "{path}  ({})",
                    it.when.map_or("no time", |w| w.source.name())
                ),
                (None, plan::Why::Identical(j)) => format!("(identical to {})", items[j].path),
                (None, plan::Why::LeftOut) => "(left out)".into(),
                (None, _) => "(not a photo or video)".into(),
            };
            println!("{}{}  ->  {to}", it.path, " ".repeat(pad));
        }
        summary(&p);
        return Ok(());
    }
    // zip: copies in the order of their new paths, then the list
    let out = o.out.unwrap();
    let io = |e: std::io::Error| Fail::Io(format!("{out}: {e}"));
    let mut order: Vec<usize> = (0..items.len())
        .filter(|&i| p.items[i].path.is_some())
        .collect();
    order.sort_by(|&a, &b| p.items[a].path.cmp(&p.items[b].path));
    let mut w = std::io::BufWriter::new(File::create(&out).map_err(io)?);
    let mut z = photosort::zipplan::ZipPlan::new();
    let mut buf = vec![0u8; 1 << 20];
    for &i in &order {
        let s = &scanned[i];
        let m = photosort::member(
            p.items[i].path.as_ref().unwrap(),
            s.size,
            s.crc,
            s.when.as_ref(),
            o.zone,
        );
        let h = z
            .add(&m)
            .map_err(|e| Fail::Io(format!("{}: {e}", items[i].path)))?;
        w.write_all(&h).map_err(io)?;
        let mut f = File::open(&files[i].0)
            .map_err(|e| Fail::Io(format!("{}: {e}", files[i].0.display())))?;
        let mut left = s.size;
        while left > 0 {
            let n = f.read(&mut buf[..left.min(1 << 20) as usize]).map_err(io)?;
            if n == 0 {
                return Err(Fail::Io(format!(
                    "{}: changed while reading",
                    files[i].0.display()
                )));
            }
            w.write_all(&buf[..n]).map_err(io)?;
            left -= n as u64;
        }
    }
    let list = plan::manifest(&items, &p);
    w.write_all(
        &z.add_inline("정리 목록.csv", list.as_bytes(), None, None)
            .map_err(|e| Fail::Io(e.into()))?,
    )
    .map_err(io)?;
    w.write_all(&z.finish()).map_err(io)?;
    w.flush().map_err(io)?;
    eprint!("{out}: ");
    summary(&p);
    Ok(())
}

fn summary(p: &plan::Plan) {
    let copied = p.items.iter().filter(|x| x.path.is_some()).count();
    let ident = p
        .items
        .iter()
        .filter(|x| matches!(x.why, plan::Why::Identical(_)))
        .count();
    let other = p
        .items
        .iter()
        .filter(|x| x.why == plan::Why::NotMedia)
        .count();
    eprintln!(
        "{} files: {copied} copied, {ident} identical copies left out, {other} not photos or videos",
        p.items.len()
    );
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(Fail::Usage(m)) => cli::usage_error(m),
        Err(Fail::Io(m)) => cli::fatal(m),
    }
}

/// The plan for `plan --json`: every file with where it goes and why, the
/// identical sets by path, and the counts.
fn plan_report(items: &[Item], p: &plan::Plan) -> String {
    use photosort::json::push_str;
    let mut s = String::from("{\"files\":[");
    for (i, (it, x)) in items.iter().zip(&p.items).enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str("{\"from\":");
        push_str(&mut s, &it.path);
        s.push_str(",\"to\":");
        match &x.path {
            Some(v) => push_str(&mut s, v),
            None => s.push_str("null"),
        }
        s.push_str(",\"why\":");
        push_str(&mut s, x.why.name());
        if let plan::Why::Identical(j) = x.why {
            s.push_str(",\"same_as\":");
            push_str(&mut s, &items[j].path);
        }
        match &it.when {
            Some(w) => {
                s.push_str(",\"at\":");
                push_str(&mut s, &w.at.display());
                s.push_str(",\"source\":");
                push_str(&mut s, w.source.name());
            }
            None => s.push_str(",\"at\":null,\"source\":null"),
        }
        s.push('}');
    }
    s.push_str("],\"identical\":[");
    for (k, g) in p.identical.iter().enumerate() {
        if k > 0 {
            s.push(',');
        }
        s.push('[');
        for (n, &i) in g.iter().enumerate() {
            if n > 0 {
                s.push(',');
            }
            push_str(&mut s, &items[i].path);
        }
        s.push(']');
    }
    let count = |f: &dyn Fn(&plan::Placed) -> bool| p.items.iter().filter(|x| f(x)).count();
    s.push_str(&format!(
        "],\"counts\":{{\"copied\":{},\"identical\":{},\"not_media\":{}}}}}",
        count(&|x| x.path.is_some()),
        count(&|x| matches!(x.why, plan::Why::Identical(_))),
        count(&|x| x.why == plan::Why::NotMedia),
    ));
    s
}
