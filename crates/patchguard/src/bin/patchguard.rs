//! `patchguard`: apply unified diffs only where they match exactly one place,
//! and write diffs whose hunks match exactly one place.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use patchguard::{ApplyError, ApplyOptions, DiffOptions, FilePatch, HunkError, Selection, apply_file, diff_hunks, parse, unified_diff, write_hunks};

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
patchguard - apply unified diffs only where they match exactly one place, and
write diffs whose hunks match exactly one place

usage:
  patchguard apply [--check] [-p N] [--root DIR] [--unidiff-zero] [--json] [--quiet] [PATCH...]
      Apply unified diffs (git or diff -u format; stdin if no PATCH or '-').
      A hunk is applied only if its context matches exactly one place in the
      file, using git apply's matching rules; otherwise nothing is written.
  patchguard diff [-U N] [--plain] [--label-old L] [--label-new L] OLD NEW
      Unified diff whose hunks each match exactly one place in OLD (context
      is widened symmetrically where needed). Use /dev/null for a created or
      deleted file. --plain gives ordinary fixed-context hunks.
  patchguard reanchor [-p N] [-U N] [--root DIR] [PATCH]
      Rewrite a patch against the files it was made from (under --root,
      default .) so that every hunk matches exactly one place. Each hunk must
      match at exactly the line its header states.

  patchguard check [...]
      Same as apply --check.

options:
  --json         apply: one JSON object for the run, {\"ok\", \"files\": [{\"file\",
                 \"status\", \"hunks\"}], \"hunks\", \"refused\", \"written\"}
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 success (diff: no differences), 1 refused (diff: differences),
2 usage, parse or I/O error
";

pub fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = cli::args().skip(1).collect();
    if args.is_empty() {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing command");
    }
    let r = match args.first().map(String::as_str) {
        Some("apply") => cmd_apply(&args[1..]),
        Some("check") => {
            let mut a = vec![String::from("--check")];
            a.extend_from_slice(&args[1..]);
            cmd_apply(&a)
        }
        Some("diff") => cmd_diff(&args[1..]),
        Some("reanchor") => cmd_reanchor(&args[1..]),
        Some("help") => {
            print!("{}", cli::usage_text(USAGE));
            Ok(0)
        }
        Some(c) => cli::usage_error(format_args!("unknown command '{c}'")),
        None => cli::usage_error("missing command"),
    };
    match r {
        Ok(c) => ExitCode::from(c),
        Err(e) => {
            eprintln!("patchguard: {e}");
            ExitCode::from(2)
        }
    }
}

struct Opts {
    check: bool,
    strip: usize,
    root: PathBuf,
    unidiff_zero: bool,
    json: bool,
    quiet: bool,
    context: usize,
    plain: bool,
    label_old: Option<String>,
    label_new: Option<String>,
    files: Vec<String>,
}

fn parse_opts(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts {
        check: false,
        strip: 1,
        root: PathBuf::from("."),
        unidiff_zero: false,
        json: false,
        quiet: false,
        context: 3,
        plain: false,
        label_old: None,
        label_new: None,
        files: Vec::new(),
    };
    let mut i = 0;
    let val = |i: &mut usize, name: &str| -> Result<String, String> {
        *i += 1;
        args.get(*i).cloned().ok_or_else(|| format!("{name} needs a value"))
    };
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "--check" => o.check = true,
            "--unidiff-zero" => o.unidiff_zero = true,
            "--json" => o.json = true,
            "--quiet" | "-q" => o.quiet = true,
            "--plain" => o.plain = true,
            "-p" => o.strip = val(&mut i, "-p")?.parse().map_err(|_| "bad -p value")?,
            "-U" => o.context = val(&mut i, "-U")?.parse().map_err(|_| "bad -U value")?,
            "--root" => o.root = PathBuf::from(val(&mut i, "--root")?),
            "--label-old" => o.label_old = Some(val(&mut i, "--label-old")?),
            "--label-new" => o.label_new = Some(val(&mut i, "--label-new")?),
            _ if a.starts_with("-p") && a.len() > 2 => o.strip = a[2..].parse().map_err(|_| "bad -p value")?,
            _ if a.starts_with("-U") && a.len() > 2 => o.context = a[2..].parse().map_err(|_| "bad -U value")?,
            _ if a.starts_with('-') && a != "-" => cli::usage_error(format_args!("unknown option '{a}'")),
            _ => o.files.push(a.to_string()),
        }
        i += 1;
    }
    Ok(o)
}

fn read_input(name: &str) -> Result<Vec<u8>, String> {
    if name == "-" {
        let mut v = Vec::new();
        cli::stdin_or_usage(USAGE);
        std::io::stdin().read_to_end(&mut v).map_err(|e| format!("stdin: {e}"))?;
        Ok(v)
    } else {
        std::fs::read(name).map_err(|e| format!("{name}: {e}"))
    }
}

fn to_path(b: &[u8]) -> Result<PathBuf, String> {
    let s = std::str::from_utf8(b).map_err(|_| format!("path is not UTF-8: {}", String::from_utf8_lossy(b)))?;
    let p = PathBuf::from(s);
    if s.is_empty() || p.is_absolute() || p.components().any(|c| matches!(c, Component::ParentDir | Component::Prefix(_))) {
        return Err(format!("refusing path outside the tree: {s}"));
    }
    Ok(p)
}

/// The paths a file patch reads and writes, relative to the root.
struct Target {
    read: Option<PathBuf>,
    write: Option<PathBuf>,
    remove: Option<PathBuf>,
    display: String,
}

fn target(fp: &FilePatch<'_>, strip: usize, root: &Path, staged: &BTreeMap<PathBuf, Option<Vec<u8>>>) -> Result<Target, String> {
    let name = |n: &Option<patchguard::Name>| -> Result<Option<PathBuf>, String> {
        match n {
            None => Ok(None),
            Some(n) => {
                let s = n.stripped(strip).ok_or_else(|| format!("cannot strip {strip} components from {}", String::from_utf8_lossy(&n.path)))?;
                to_path(s).map(Some)
            }
        }
    };
    let old = name(&fp.old_name)?;
    let new = name(&fp.new_name)?;
    let exists = |p: &PathBuf| staged.get(p).map(|c| c.is_some()).unwrap_or_else(|| root.join(p).is_file());
    let t = if fp.is_new {
        let w = new.ok_or("new file without a name")?;
        Target { read: None, write: Some(w.clone()), remove: None, display: w.display().to_string() }
    } else if fp.is_delete {
        let r = old.ok_or("deleted file without a name")?;
        Target { read: Some(r.clone()), write: None, remove: Some(r.clone()), display: r.display().to_string() }
    } else if fp.is_git {
        let r = old.ok_or("missing old name")?;
        let w = new.unwrap_or_else(|| r.clone());
        let remove = if fp.is_rename && w != r { Some(r.clone()) } else { None };
        Target { read: Some(r), write: Some(w.clone()), remove, display: w.display().to_string() }
    } else {
        // Traditional patch: like GNU patch, use whichever name exists, preferring the new one.
        let p = match (&old, &new) {
            (_, Some(n)) if exists(n) => n.clone(),
            (Some(o), _) if exists(o) => o.clone(),
            (_, Some(n)) => n.clone(),
            (Some(o), None) => o.clone(),
            (None, None) => return Err(String::from("file patch without names")),
        };
        Target { read: Some(p.clone()), write: Some(p.clone()), remove: None, display: p.display().to_string() }
    };
    Ok(t)
}

fn load(p: &Path, root: &Path, staged: &BTreeMap<PathBuf, Option<Vec<u8>>>) -> Result<Option<Vec<u8>>, String> {
    if let Some(c) = staged.get(p) {
        return Ok(c.clone());
    }
    let full = root.join(p);
    match std::fs::read(&full) {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", full.display())),
    }
}

fn describe(e: &ApplyError, file: &str) -> String {
    let head = format!("{file}: hunk {} ({}, patch line {})", e.hunk + 1, e.header, e.patch_line);
    match &e.kind {
        HunkError::Ambiguous { lines, git_pick } => {
            let ls: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
            format!(
                "{head}: context matches {} places (lines {}).\n  git apply would have used line {git_pick} without a warning.\n  Regenerate the patch with `patchguard diff`, or run `patchguard reanchor` on the files it was made from.",
                lines.len(),
                ls.join(", ")
            )
        }
        HunkError::NotFound { closest } => match closest {
            Some((line, m, first)) => {
                format!("{head}: context not found. Closest: line {line} ({m} lines match, first difference at preimage line {}).", first + 1)
            }
            None => format!("{head}: context not found."),
        },
        HunkError::Moved { lines } => {
            let ls: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
            format!("{head}: does not match at its stated line; it matches at line(s) {}. The file changed since the patch was made.", ls.join(", "))
        }
    }
}

fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn json_err(e: &ApplyError) -> String {
    let base = format!("\"hunk\":{},\"header\":{},\"patch_line\":{}", e.hunk + 1, json_str(&e.header), e.patch_line);
    match &e.kind {
        HunkError::Ambiguous { lines, git_pick } => format!(
            "{{{base},\"status\":\"ambiguous\",\"candidates\":[{}],\"git_would_pick\":{git_pick}}}",
            lines.iter().map(|l| l.to_string()).collect::<Vec<_>>().join(",")
        ),
        HunkError::NotFound { closest: Some((l, m, f)) } => {
            format!("{{{base},\"status\":\"not_found\",\"closest\":{{\"line\":{l},\"matching\":{m},\"first_difference\":{}}}}}", f + 1)
        }
        HunkError::NotFound { closest: None } => format!("{{{base},\"status\":\"not_found\"}}"),
        HunkError::Moved { lines } => {
            format!("{{{base},\"status\":\"moved\",\"candidates\":[{}]}}", lines.iter().map(|l| l.to_string()).collect::<Vec<_>>().join(","))
        }
    }
}

fn cmd_apply(args: &[String]) -> Result<u8, String> {
    let o = parse_opts(args)?;
    let inputs = if o.files.is_empty() { vec![String::from("-")] } else { o.files.clone() };
    let opts = ApplyOptions { selection: Selection::Unique, unidiff_zero: o.unidiff_zero };
    let mut staged: BTreeMap<PathBuf, Option<Vec<u8>>> = BTreeMap::new();
    let mut modes: Vec<(PathBuf, u32)> = Vec::new();
    let mut report: Vec<String> = Vec::new();
    let (mut nhunks, mut nfiles, mut refused) = (0usize, 0usize, 0usize);
    for name in &inputs {
        let text = read_input(name)?;
        let patch = parse(&text).map_err(|e| format!("{name}: {e}"))?;
        if patch.files.is_empty() {
            return Err(format!("{name}: no patch found"));
        }
        for fp in &patch.files {
            if fp.is_binary {
                return Err(String::from("binary patches are not supported"));
            }
            let t = target(fp, o.strip, &o.root, &staged)?;
            let old = match &t.read {
                Some(p) => {
                    let c = load(p, &o.root, &staged)?;
                    if c.is_none() {
                        return Err(format!("{}: no such file", p.display()));
                    }
                    c
                }
                None => {
                    if let Some(w) = &t.write {
                        if load(w, &o.root, &staged)?.is_some() {
                            return Err(format!("{}: already exists", w.display()));
                        }
                    }
                    None
                }
            };
            nfiles += 1;
            nhunks += fp.hunks.len();
            match apply_file(old.as_deref(), fp, &opts) {
                Ok(res) => {
                    let content = match res {
                        Some(a) => a.content,
                        None => Vec::new(),
                    };
                    if let Some(r) = &t.remove {
                        staged.insert(r.clone(), None);
                    }
                    if let Some(w) = &t.write {
                        staged.insert(w.clone(), Some(content));
                        if let Some(m) = fp.new_mode {
                            modes.push((w.clone(), m));
                        }
                    }
                    if o.json {
                        report.push(format!("{{\"file\":{},\"status\":\"ok\"}}", json_str(&t.display)));
                    }
                }
                Err(errs) => {
                    refused += errs.len();
                    if o.json {
                        let hs: Vec<String> = errs.iter().map(json_err).collect();
                        report.push(format!("{{\"file\":{},\"status\":\"refused\",\"hunks\":[{}]}}", json_str(&t.display), hs.join(",")));
                    } else {
                        for e in &errs {
                            eprintln!("patchguard: refused {}", describe(e, &t.display));
                        }
                    }
                }
            }
        }
    }
    if o.json {
        println!(
            "{{\"ok\":{},\"files\":[{}],\"hunks\":{nhunks},\"refused\":{refused},\"written\":{}}}",
            refused == 0,
            report.join(","),
            refused == 0 && !o.check
        );
    }
    if refused > 0 {
        if !o.json {
            eprintln!("patchguard: {refused} of {nhunks} hunks refused; nothing was written.");
        }
        return Ok(1);
    }
    if !o.check {
        for (p, c) in &staged {
            let full = o.root.join(p);
            match c {
                Some(bytes) => {
                    if let Some(d) = full.parent() {
                        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
                    }
                    std::fs::write(&full, bytes).map_err(|e| format!("{}: {e}", full.display()))?;
                }
                None => {
                    if full.exists() {
                        std::fs::remove_file(&full).map_err(|e| format!("{}: {e}", full.display()))?;
                    }
                }
            }
        }
        #[cfg(unix)]
        for (p, m) in &modes {
            use std::os::unix::fs::PermissionsExt;
            let full = o.root.join(p);
            std::fs::set_permissions(&full, std::fs::Permissions::from_mode(m & 0o777)).map_err(|e| format!("{}: {e}", full.display()))?;
        }
    }
    if !o.quiet && !o.json {
        let verb = if o.check { "would apply" } else { "applied" };
        eprintln!("patchguard: {verb} {nhunks} hunks to {nfiles} files; every hunk matched exactly one place.");
    }
    Ok(0)
}

fn cmd_diff(args: &[String]) -> Result<u8, String> {
    let o = parse_opts(args)?;
    if o.files.len() != 2 {
        return Err(format!("diff needs OLD and NEW\n{USAGE}"));
    }
    if !o.plain && o.context == 0 {
        return Err(String::from("-U0 cannot anchor insertions; use -U1 or more"));
    }
    let rd = |f: &str| -> Result<Vec<u8>, String> { if f == "/dev/null" { Ok(Vec::new()) } else { read_input(f) } };
    let old = rd(&o.files[0])?;
    let new = rd(&o.files[1])?;
    let label = |f: &str, pre: &str| if f == "/dev/null" { String::from("/dev/null") } else { format!("{pre}{f}") };
    let lo = o.label_old.clone().unwrap_or_else(|| label(&o.files[0], "a/"));
    let ln = o.label_new.clone().unwrap_or_else(|| label(&o.files[1], "b/"));
    let opts = DiffOptions { context: o.context, unique: !o.plain };
    let out = unified_diff(&old, &new, lo.as_bytes(), ln.as_bytes(), &opts);
    if !o.plain && !o.quiet {
        warn_half(&diff_hunks(&old, &new, &opts), &lo);
    }
    std::io::stdout().write_all(&out).map_err(|e| e.to_string())?;
    Ok(if out.is_empty() { 0 } else { 1 })
}

/// Hunks whose right anchor is impossible (the rest of the file after the
/// change also occurs earlier) are only protected on the left.
fn warn_half(hs: &[patchguard::GenHunk], file: &str) {
    for (i, h) in hs.iter().enumerate() {
        if !h.anchored {
            eprintln!(
                "patchguard: note: {file}: hunk {} is anchored only above the change: the file's remaining {} lines also occur earlier in the file.",
                i + 1,
                h.trailing()
            );
        }
    }
}

fn cmd_reanchor(args: &[String]) -> Result<u8, String> {
    let o = parse_opts(args)?;
    if o.context == 0 {
        return Err(String::from("-U0 cannot anchor insertions; use -U1 or more"));
    }
    let name = o.files.first().cloned().unwrap_or_else(|| String::from("-"));
    let text = read_input(&name)?;
    let patch = parse(&text).map_err(|e| format!("{name}: {e}"))?;
    let opts = ApplyOptions { selection: Selection::Exact, unidiff_zero: o.unidiff_zero };
    let staged = BTreeMap::new();
    let mut out = Vec::new();
    let (mut before, mut after, mut widened) = (0usize, 0usize, 0usize);
    let mut failed = false;
    for fp in &patch.files {
        if fp.is_binary {
            return Err(String::from("binary patches are not supported"));
        }
        let t = target(fp, o.strip, &o.root, &staged)?;
        let old = match &t.read {
            Some(p) => Some(load(p, &o.root, &staged)?.ok_or_else(|| format!("{}: no such file", p.display()))?),
            None => None,
        };
        let res = match apply_file(old.as_deref(), fp, &opts) {
            Ok(r) => r,
            Err(errs) => {
                for e in &errs {
                    eprintln!("patchguard: cannot re-anchor {}", describe(e, &t.display));
                }
                failed = true;
                continue;
            }
        };
        let base = old.unwrap_or_default();
        let new = res.map(|a| a.content).unwrap_or_default();
        let hs = diff_hunks(&base, &new, &DiffOptions { context: o.context, unique: true });
        if !o.quiet {
            warn_half(&hs, &t.display);
        }
        before += fp.hunks.len();
        after += hs.len();
        widened += hs.iter().filter(|h| h.context > o.context).count();
        if hs.is_empty() && !fp.is_git {
            continue;
        }
        out.extend_from_slice(fp.header);
        write_hunks(&mut out, &base, &new, &hs);
    }
    if failed {
        eprintln!("patchguard: nothing written; the patch does not match the files it claims to be made from.");
        return Ok(1);
    }
    std::io::stdout().write_all(&out).map_err(|e| e.to_string())?;
    if !o.quiet {
        eprintln!("patchguard: re-anchored {before} hunks into {after}; {widened} needed more than {} lines of context.", o.context);
    }
    Ok(0)
}
