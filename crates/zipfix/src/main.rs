//! `zipfix` command line.
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use zipfix::{Action, InFile, Options, Report, Target, analyze, fix, json, make};

const USAGE: &str = "zipfix: fix Korean file names in ZIP archives between macOS and Windows

usage:
  zipfix check <zip> [options]             what each name looks like elsewhere and what it becomes
  zipfix fix <zip> [-o <out.zip>] [options] rewrite the names; data bytes are copied untouched
                                           (default output: <zip without .zip>-fixed.zip)
  zipfix make <out.zip> <file or folder>... new archive with composed, Windows-safe names
  zipfix -h | --help                       this text
  zipfix -V | --version                    version

options:
  --cp949        write CP949 names (old Windows tools, ALZip) instead of UTF-8 with the flag
  --keep-junk    keep __MACOSX, ._*, .DS_Store, Thumbs.db, desktop.ini
  --no-windows   do not change characters and names Windows refuses
  --json         print the report as JSON

exit status: 0 ok (check: nothing to fix), 1 check found names to fix or the archive was rejected,
2 usage or I/O error";

struct Fail(u8, String);
impl From<String> for Fail {
    fn from(s: String) -> Self {
        Fail(2, s)
    }
}
impl From<zipkit::Error> for Fail {
    fn from(e: zipkit::Error) -> Self {
        Fail(1, e.to_string())
    }
}

fn print_report(r: &Report, as_json: bool) {
    if as_json {
        println!("{}", json::report(r));
        return;
    }
    for i in &r.items {
        let what = match i.action {
            Action::Keep => "keep  ",
            Action::Rename => "rename",
            Action::Drop => "drop  ",
        };
        let notes: Vec<String> = i.notes.iter().map(|n| n.id()).collect();
        let shown = if i.seen_elsewhere != i.read { format!("  [elsewhere: {}]", i.seen_elsewhere) } else { String::new() };
        if i.action == Action::Rename && i.name != i.read {
            println!("{what} {:<12} {} -> {}{shown}  {}", i.source.id(), i.read, i.name, notes.join(" "));
        } else {
            println!("{what} {:<12} {}{shown}  {}", i.source.id(), i.read, notes.join(" "));
        }
    }
    println!(
        "# {} entries, origin {}, {} renamed, {} dropped, {} garbled elsewhere, {} decomposed (macOS), {} encrypted",
        r.items.len(),
        r.origin.id(),
        r.renamed,
        r.dropped,
        r.garbled,
        r.decomposed,
        r.encrypted
    );
}

fn walk(base: &Path, p: &Path, out: &mut Vec<InFile>) -> Result<(), Fail> {
    let rel = p.strip_prefix(base).unwrap_or(p).to_string_lossy().replace('\\', "/");
    let meta = std::fs::metadata(p).map_err(|e| format!("{}: {e}", p.display()))?;
    let mtime = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs());
    if meta.is_dir() {
        if !rel.is_empty() {
            out.push(InFile { path: format!("{rel}/"), data: Vec::new(), mtime });
        }
        let mut kids: Vec<PathBuf> = std::fs::read_dir(p)
            .map_err(|e| format!("{}: {e}", p.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .collect();
        kids.sort();
        for k in kids {
            walk(base, &k, out)?;
        }
    } else {
        let data = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
        out.push(InFile { path: rel, data, mtime });
    }
    Ok(())
}

fn run(args: &[String]) -> Result<u8, Fail> {
    let mut opt = Options::default();
    let mut as_json = false;
    let mut out: Option<String> = None;
    let mut pos = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--cp949" => opt.target = Target::Cp949,
            "--keep-junk" => opt.drop_junk = false,
            "--no-windows" => opt.windows_safe = false,
            "--json" => as_json = true,
            "-o" => out = Some(it.next().ok_or_else(|| Fail(2, USAGE.into()))?.clone()),
            s if s.starts_with('-') && s.len() > 1 => return Err(Fail(2, format!("unknown option '{s}'\nTry 'zipfix --help'."))),
            _ => pos.push(a.clone()),
        }
    }
    let cmd = pos.first().map(String::as_str).unwrap_or("");
    let read = |p: &str| std::fs::read(p).map_err(|e| Fail(2, format!("{p}: {e}")));
    match cmd {
        "check" if pos.len() == 2 => {
            let r = analyze(&read(&pos[1])?, &opt)?;
            print_report(&r, as_json);
            Ok(if r.clean { 0 } else { 1 })
        }
        "fix" if pos.len() == 2 => {
            let (r, z) = fix(&read(&pos[1])?, &opt)?;
            let dst = out.unwrap_or_else(|| format!("{}-fixed.zip", pos[1].strip_suffix(".zip").unwrap_or(&pos[1])));
            std::fs::write(&dst, z).map_err(|e| format!("{dst}: {e}"))?;
            print_report(&r, as_json);
            if !as_json {
                println!("# wrote {dst}");
            }
            Ok(0)
        }
        "make" if pos.len() >= 3 => {
            let mut files = Vec::new();
            for p in &pos[2..] {
                let p = Path::new(p);
                let base = p.parent().unwrap_or(Path::new(""));
                walk(base, p, &mut files)?;
            }
            let (r, z) = make(&files, &opt)?;
            std::fs::write(&pos[1], z).map_err(|e| format!("{}: {e}", pos[1]))?;
            print_report(&r, as_json);
            Ok(0)
        }
        "" => Err(Fail(2, USAGE.into())),
        _ => Err(Fail(2, format!("unknown command or wrong arguments: {}\nTry 'zipfix --help'.", pos.join(" ")))),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "-V" || a == "--version") {
        println!("zipfix {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    match run(&args) {
        Ok(code) => ExitCode::from(code),
        Err(Fail(code, msg)) => {
            eprintln!("zipfix: {msg}");
            ExitCode::from(code)
        }
    }
}
