//! `renamer`: rename a folder of files by rules, an old → new table or a roster template,
//! with a preview, an undo list, and renamed copies as a ZIP.
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use fname::json::{self, Value, s};
use renamer::Copy;

// a copy of scripts/cli_std.rs (scripts/cli-sync.sh); not reformatted here
#[rustfmt::skip]
#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "renamer - 파일 이름 일괄 정리: rename a folder of files by rules, a table or a roster

usage:
  renamer plan  REQUEST.json [DIR] [--zone +HH:MM]
  renamer apply REQUEST.json DIR -o UNDO.csv [--zone +HH:MM]
  renamer zip   REQUEST.json DIR -o OUT.zip [--zone +HH:MM]
  renamer undo  LIST.csv [DIR] [--apply] [--target T]
  renamer table FILE [--as roster|map] [--names DIR]

REQUEST.json is fname's plan request (target, rules, roster, vars; see
crates/fname/src/api.rs). With DIR its file list comes from the folder: the
files directly in DIR, sorted by name, each with its modified time and, for a
photo, when it was taken (EXIF); the folders in DIR are names to keep clear of.

plan    prints the plan and its preview as one JSON object: {plan: fname's
        plan (files from -> to with reasons, steps, issues, roster report),
        view: marks per file, counts, people with no file, notes}
apply   renames the files in DIR by the plan's steps (cycles go through a
        temporary name) and writes the undo list (순서,지금 이름,바꿀 이름,이유)
zip     writes renamed copies of the files in DIR into OUT.zip, stored, with
        their modified times (the same bytes as the web app's zip); DIR is
        only read
undo    prints the plan that puts the names back from an undo list (or a plan
        JSON); with DIR, checks that the folder's names allow it, and with
        --apply runs it there
table   reads an .xlsx, CSV or TSV (UTF-8, UTF-16 or CP949) and prints its
        rows; --as roster reads people (학번, 이름, other columns as fields),
        --as map reads old -> new pairs (an old name without its extension is
        widened to the one file in --names DIR with that stem)

options:
  -o, --out FILE    apply: the undo list to write; zip: the archive to write
  --zone +HH:MM     zone of the modified times (default +09:00)
  --target T        undo: windows, macos, linux, onedrive or all (default all)
  --apply           undo: rename the files in DIR
  --as KIND         table: rows (default), roster or map
  --names DIR       table --as map: the folder whose names the old names match
  -h, --help        this text;  -V, --version  the version

exit status: 0 done; 1 the plan has errors (plan, apply), the undo cannot
run (undo), or a table cannot be read; 2 usage error or a file that cannot be
read or written.";

struct Fail(i32, String);

impl From<std::io::Error> for Fail {
    fn from(e: std::io::Error) -> Fail {
        Fail(2, e.to_string())
    }
}

fn usage(msg: impl Into<String>) -> Fail {
    Fail(2, format!("{}\nTry 'renamer --help'.", msg.into()))
}

#[derive(Default)]
struct Opts {
    out: Option<PathBuf>,
    zone: i64,
    target: Option<String>,
    apply: bool,
    kind: Option<String>,
    names: Option<PathBuf>,
    ops: Vec<String>,
}

fn parse_zone(z: &str) -> Option<i64> {
    let b = z.as_bytes();
    if b.len() != 6 || !(b[0] == b'+' || b[0] == b'-') || b[3] != b':' {
        return None;
    }
    let h: i64 = z[1..3].parse().ok()?;
    let m: i64 = z[4..6].parse().ok()?;
    if h > 14 || m > 59 {
        return None;
    }
    Some(if b[0] == b'-' { -(h * 60 + m) } else { h * 60 + m })
}

fn parse(args: Vec<String>) -> Result<Opts, Fail> {
    let mut o = Opts { zone: 9 * 60, ..Opts::default() };
    let mut it = args.into_iter();
    let mut rest = false;
    while let Some(a) = it.next() {
        if rest {
            o.ops.push(a);
            continue;
        }
        let mut val = |name: &str| it.next().ok_or_else(|| usage(format!("option '{name}' needs a value")));
        match a.as_str() {
            "--" => rest = true,
            "-o" | "--out" => o.out = Some(PathBuf::from(val("--out")?)),
            "--zone" => {
                let z = val("--zone")?;
                o.zone = parse_zone(&z).ok_or_else(|| usage(format!("bad zone '{z}' (+HH:MM)")))?;
            }
            "--target" => o.target = Some(val("--target")?),
            "--apply" => o.apply = true,
            "--as" => o.kind = Some(val("--as")?),
            "--names" => o.names = Some(PathBuf::from(val("--names")?)),
            x if x.starts_with('-') && x.len() > 1 => return Err(usage(format!("unknown option '{x}'"))),
            _ => o.ops.push(a),
        }
    }
    Ok(o)
}

fn read(p: &str) -> Result<Vec<u8>, Fail> {
    let mut v = Vec::new();
    if p == "-" {
        std::io::stdin().read_to_end(&mut v)?;
    } else {
        File::open(p).map_err(|e| Fail(2, format!("{p}: {e}")))?.read_to_end(&mut v)?;
    }
    Ok(v)
}

/// Civil date of days since 1970-01-01.
fn civil(days: i64) -> (i64, u8, u8) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// `YYYY-MM-DD HH:MM:SS` of Unix seconds in a zone (minutes east of UTC).
fn local(unix: i64, zone: i64) -> String {
    let t = unix + zone * 60;
    let (y, m, d) = civil(t.div_euclid(86_400));
    let r = t.rem_euclid(86_400);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}", r / 3600, r / 60 % 60, r % 60)
}

struct Entry {
    name: String,
    path: PathBuf,
    unix: Option<i64>,
}

/// The files directly in `dir` (sorted by name) and its folders.
fn listing(dir: &Path) -> Result<(Vec<Entry>, Vec<String>), Fail> {
    let mut files = Vec::new();
    let mut dirs = Vec::new();
    for e in fs::read_dir(dir).map_err(|e| Fail(2, format!("{}: {e}", dir.display())))? {
        let e = e?;
        let name =
            e.file_name().into_string().map_err(|n| Fail(2, format!("{}: name is not UTF-8", n.to_string_lossy())))?;
        let md = e.metadata()?;
        if md.is_dir() {
            dirs.push(name);
        } else if md.is_file() {
            let unix = md
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64);
            files.push(Entry { name, path: e.path(), unix });
        }
    }
    files.sort_by(|a, b| a.name.cmp(&b.name));
    dirs.sort();
    Ok((files, dirs))
}

const PHOTO: &[&str] = &["jpg", "jpeg", "png", "webp", "heic", "heif", "avif"];

fn taken_of(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if !PHOTO.contains(&ext.as_str()) {
        return None;
    }
    let mut head = Vec::new();
    File::open(path).ok()?.take(256 << 10).read_to_end(&mut head).ok()?;
    match renamer::taken(&head).get("taken") {
        Some(Value::Str(t)) => Some(t.clone()),
        _ => None,
    }
}

fn set(v: &mut Value, key: &str, x: Value) {
    if let Value::Obj(m) = v {
        match m.iter_mut().find(|(k, _)| k == key) {
            Some((_, slot)) => *slot = x,
            None => m.push((key.to_string(), x)),
        }
    }
}

/// The request with its files (and folders to keep clear of) from `dir`.
fn request(path: &str, dir: Option<&Path>, zone: i64) -> Result<(String, Vec<Entry>), Fail> {
    let text = String::from_utf8(read(path)?).map_err(|_| Fail(2, format!("{path}: not UTF-8")))?;
    let Some(dir) = dir else { return Ok((text, Vec::new())) };
    let mut v = json::parse(&text).map_err(|e| Fail(2, format!("{path}: {e}")))?;
    let (files, dirs) = listing(dir)?;
    let list = files
        .iter()
        .map(|f| {
            let mut o = vec![("name".to_string(), s(&f.name))];
            if let Some(t) = taken_of(&f.path) {
                o.push(("taken".into(), s(&t)));
            }
            if let Some(u) = f.unix {
                o.push(("modified".into(), s(&local(u, zone))));
            }
            Value::Obj(o)
        })
        .collect();
    set(&mut v, "files", Value::Arr(list));
    let mut existing: Vec<Value> = match v.get("existing") {
        Some(Value::Arr(a)) => a.clone(),
        _ => Vec::new(),
    };
    existing.extend(dirs.iter().map(|d| s(d)));
    set(&mut v, "existing", Value::Arr(existing));
    if v.get("dir").is_none() {
        if let Ok(abs) = fs::canonicalize(dir) {
            if let Some(a) = abs.to_str() {
                set(&mut v, "dir", s(a));
            }
        }
    }
    Ok((json::to_string(&v), files))
}

fn plan_of(req: &str) -> Result<(Value, String), Fail> {
    let (meta, csv) = renamer::plan(req).map_err(|e| Fail(2, e))?;
    Ok((json::parse(&meta).map_err(|e| Fail(2, format!("{e}")))?, csv))
}

fn errors(meta: &Value) -> i64 {
    match meta.get("view").and_then(|v| v.get("counts")).and_then(|c| c.get("errors")) {
        Some(Value::Int(n)) => *n,
        _ => 0,
    }
}

/// Run plan steps in `dir`, stopping at the first that fails.
fn run_steps(dir: &Path, steps: &[Value]) -> Result<usize, Fail> {
    for (i, st) in steps.iter().enumerate() {
        let (Some(Value::Str(a)), Some(Value::Str(b))) = (st.get("from"), st.get("to")) else { continue };
        let to = dir.join(b);
        // fname orders the steps so that no target is in use; refuse rather than overwrite
        if to.symlink_metadata().is_ok() && fname::key(a, fname::Os::All) != fname::key(b, fname::Os::All) {
            return Err(Fail(2, format!("step {}: {b} is already there; stopped after {i} renames", i + 1)));
        }
        fs::rename(dir.join(a), &to)
            .map_err(|e| Fail(2, format!("step {}: {a} -> {b}: {e}; stopped after {i} renames", i + 1)))?;
    }
    Ok(steps.len())
}

fn steps(v: &Value) -> Vec<Value> {
    match v.get("steps") {
        Some(Value::Arr(a)) => a.clone(),
        _ => Vec::new(),
    }
}

fn main_() -> Result<i32, Fail> {
    cli::std_flags(USAGE);
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        return Err(usage("missing command"));
    }
    let cmd = args.remove(0);
    let o = parse(args)?;
    let out = std::io::stdout();
    let mut out = out.lock();
    match cmd.as_str() {
        "plan" | "apply" | "zip" => {
            let req = o.ops.first().ok_or_else(|| usage("missing REQUEST.json"))?;
            let dir = o.ops.get(1).map(PathBuf::from);
            if o.ops.len() > 2 {
                return Err(usage("too many operands"));
            }
            if cmd != "plan" && (dir.is_none() || o.out.is_none()) {
                return Err(usage(format!("{cmd} needs DIR and -o FILE")));
            }
            let (text, files) = request(req, dir.as_deref(), o.zone)?;
            let (meta, csv) = plan_of(&text)?;
            let bad = errors(&meta);
            match cmd.as_str() {
                "plan" => {
                    writeln!(out, "{}", json::to_string(&meta))?;
                }
                "apply" => {
                    if bad > 0 {
                        eprintln!("renamer: the plan has {bad} errors; nothing renamed");
                        return Ok(1);
                    }
                    let plan = meta.get("plan").cloned().unwrap_or(Value::Null);
                    let undo = o.out.as_ref().expect("checked");
                    fs::write(undo, csv.as_bytes()).map_err(|e| Fail(2, format!("{}: {e}", undo.display())))?;
                    let n = run_steps(dir.as_deref().expect("checked"), &steps(&plan))?;
                    eprintln!("renamer: {n} renames done; undo list in {}", undo.display());
                }
                _ => {
                    let plan = meta.get("plan").cloned().unwrap_or(Value::Null);
                    let Some(Value::Arr(pf)) = plan.get("files") else {
                        return Err(Fail(2, "no files in plan".into()));
                    };
                    let mut copies = Vec::new();
                    for (f, r) in files.iter().zip(pf) {
                        let to = match r.get("to") {
                            Some(Value::Str(t)) => t.clone(),
                            _ => f.name.clone(),
                        };
                        let data = fs::read(&f.path).map_err(|e| Fail(2, format!("{}: {e}", f.path.display())))?;
                        copies.push((
                            Copy {
                                name: to,
                                size: data.len() as u64,
                                crc: zipkit::crc32::crc32(&data),
                                local: f.unix.and_then(|u| fname::DateTime::parse(&local(u, o.zone))),
                                unix: f.unix,
                            },
                            f.path.clone(),
                        ));
                    }
                    let list: Vec<Copy> = copies.iter().map(|(c, _)| c.clone()).collect();
                    let (lens, recs) = renamer::zip_records(&list).map_err(|e| Fail(2, e))?;
                    let path = o.out.as_ref().expect("checked");
                    let mut w = std::io::BufWriter::new(
                        File::create(path).map_err(|e| Fail(2, format!("{}: {e}", path.display())))?,
                    );
                    let mut at = 0;
                    for ((_, p), l) in copies.iter().zip(&lens) {
                        w.write_all(&recs[at..at + l])?;
                        at += l;
                        w.write_all(&fs::read(p)?)?;
                    }
                    w.write_all(&recs[at..])?;
                    w.flush()?;
                    eprintln!("renamer: {} copies in {}", copies.len(), path.display());
                }
            }
            Ok(if bad > 0 { 1 } else { 0 })
        }
        "undo" => {
            let list = o.ops.first().ok_or_else(|| usage("missing LIST.csv"))?;
            let dir = o.ops.get(1).map(PathBuf::from);
            let mut opts = vec![("target".to_string(), s(o.target.as_deref().unwrap_or("all")))];
            if let Some(d) = &dir {
                let (files, dirs) = listing(d)?;
                let names = files.iter().map(|f| s(&f.name)).chain(dirs.iter().map(|d| s(d))).collect();
                opts.push(("names".into(), Value::Arr(names)));
            }
            let r = renamer::run("undo", &read(list)?, json::to_string(&Value::Obj(opts)).as_bytes());
            let meta = json::parse(&r.meta).map_err(|e| Fail(2, format!("{e}")))?;
            if let Some(Value::Str(m)) = meta.get("message") {
                return Err(Fail(1, m.clone()));
            }
            writeln!(out, "{}", r.meta)?;
            let ready = !matches!(meta.get("check").and_then(|c| c.get("ready")), Some(Value::Bool(false)));
            if o.apply {
                let d = dir.as_deref().ok_or_else(|| usage("--apply needs DIR"))?;
                if !ready {
                    eprintln!("renamer: the folder's names do not allow this undo; nothing renamed");
                    return Ok(1);
                }
                let n = run_steps(d, &steps(meta.get("plan").unwrap_or(&Value::Null)))?;
                eprintln!("renamer: {n} renames undone");
            }
            Ok(if ready { 0 } else { 1 })
        }
        "table" => {
            let file = o.ops.first().ok_or_else(|| usage("missing FILE"))?;
            let mut opts = vec![
                ("as".to_string(), s(o.kind.as_deref().unwrap_or("rows"))),
                ("preview".into(), Value::Int(100_000)),
            ];
            if let Some(d) = &o.names {
                let (files, _) = listing(d)?;
                opts.push(("names".into(), Value::Arr(files.iter().map(|f| s(&f.name)).collect())));
            }
            let r = renamer::run("table", &read(file)?, json::to_string(&Value::Obj(opts)).as_bytes());
            let meta = json::parse(&r.meta).map_err(|e| Fail(2, format!("{e}")))?;
            if let Some(Value::Str(m)) = meta.get("message") {
                return Err(Fail(1, format!("{file}: {m}")));
            }
            writeln!(out, "{}", r.meta)?;
            Ok(0)
        }
        other => Err(usage(format!("unknown command '{other}'"))),
    }
}

fn main() -> ExitCode {
    match main_() {
        Ok(c) => ExitCode::from(c as u8),
        Err(Fail(code, msg)) => {
            eprintln!("renamer: {msg}");
            ExitCode::from(code as u8)
        }
    }
}
