//! `ignorespec`: git's ignore rules without git.
//!
//!   ignorespec why [--json] PATH...        explain why each path is (not) ignored
//!   ignorespec check [-v] [-n] [-z] [--stdin] [--no-index] PATH...
//!                                          same output as `git check-ignore`
//!   ignorespec ls [-i] [-z]                list untracked files (or ignored ones,
//!                                          with -i), like `git ls-files -o [-i]
//!                                          --exclude-standard`
//!   ignorespec glob [OPTIONS] WORD...      bash's pathname expansion of each
//!                                          WORD (globstar, nullglob), optionally
//!                                          without the paths git ignores
//!   ignorespec conform FILE...             run conformance case files
//!   ignorespec conform-glob FILE...        run glob conformance case files
//!
//! Options for every command (before it):
//!   -C DIR          run as if started in DIR
//!   --plain         no git repository: the current directory is the top and
//!                   only .gitignore files count
//!   --before-2.52   follow git releases older than 2.52.0 (see SPEC.md 4.3)
//!   --ignore-case / --no-ignore-case   override core.ignoreCase
//!
//! Exit status (check, why): 0 if some path is ignored, 1 if none, 128 on
//! error, as `git check-ignore`.

use ignorespec::case::Case;
use ignorespec::fs::Repo;
use ignorespec::index::Index;
use ignorespec::{Decision, Dialect, Explanation, Ignore, Match};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

struct Global {
    cwd: PathBuf,
    plain: bool,
    dialect: Option<Dialect>,
    ignore_case: Option<bool>,
}

fn die(msg: impl std::fmt::Display) -> ExitCode {
    eprintln!("ignorespec: {msg}");
    ExitCode::from(128)
}

#[path = "../cli_std.rs"]
mod cli;

const USAGE: &str = "\
ignorespec - git's ignore rules without git: decides every path exactly as git does

usage: ignorespec [-C DIR] [--plain] [--before-2.52] [--[no-]ignore-case] <command> ...
commands:
  why [--json] PATH...           explain why each path is or is not ignored
  check [-v] [-n] [-z] [--stdin] [--no-index] PATH...
                                 same output as git check-ignore
  ls [-i] [-z] [--directory]      untracked files (-i: ignored files), like
                                 git ls-files -o [-i] --exclude-standard
  glob [--dotglob] [--nocaseglob] [--no-globstar] [-z]
       [--exclude-standard | --ignored] WORD...
                                 bash's expansion of each WORD (brace expansion,
                                 then globstar + nullglob pathname expansion, C
                                 locale); --exclude-standard drops what git
                                 ignores, --ignored keeps only that
  conform FILE...                run conformance case files (SPEC.md format)
  conform-glob FILE...           run glob conformance case files (GLOB.md)

options (before the command):
  -C DIR             run as if started in DIR
  --plain            no git repository: the current directory is the top and
                     only .gitignore files count
  --before-2.52      follow git releases older than 2.52.0 (SPEC.md 4.3)
  --[no-]ignore-case override core.ignoreCase
  -h, --help         print this help
  -V, --version      print the version

exit status: check and why, as git check-ignore: 0 some path is ignored, 1 none
is, 128 an error; conform: 0 all cases pass, 1 a case fails; 2 usage error
";

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut g = Global {
        cwd: std::env::current_dir().unwrap_or_default(),
        plain: false,
        dialect: None,
        ignore_case: None,
    };
    while let Some(a) = args.first().cloned() {
        match a.as_str() {
            "-C" if args.len() > 1 => {
                g.cwd = g.cwd.join(&args[1]);
                args.drain(..2);
            }
            "--plain" => {
                g.plain = true;
                args.remove(0);
            }
            "--before-2.52" => {
                g.dialect = Some(Dialect::Before2_52);
                args.remove(0);
            }
            "--ignore-case" => {
                g.ignore_case = Some(true);
                args.remove(0);
            }
            "--no-ignore-case" => {
                g.ignore_case = Some(false);
                args.remove(0);
            }
            _ => break,
        }
    }
    if args.is_empty() {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing command");
    }
    let cmd = args.remove(0);
    match cmd.as_str() {
        "why" => why(&g, &args),
        "check" | "check-ignore" => check(&g, &args),
        "ls" => ls(&g, &args),
        "conform" => conform(&args),
        "glob" => glob(&g, &args),
        "conform-glob" => conform_glob(&args),
        _ => cli::usage_error(format_args!("unknown command '{cmd}'")),
    }
}

fn open(g: &Global) -> io::Result<(Repo, Option<Index>)> {
    let mut repo = if g.plain {
        Repo::plain(&g.cwd)?
    } else {
        Repo::discover(&g.cwd)?
    };
    if let Some(d) = g.dialect {
        repo.base.set_dialect(d);
    }
    if let Some(ic) = g.ignore_case {
        repo.base.set_ignore_case(ic);
    }
    let index = match &repo.git_dir {
        Some(gd) => Index::load(&gd.join("index"), repo.config.sha256)?,
        None => None,
    };
    Ok((repo, index))
}

// ---- quoting, as git's quote_c_style with core.quotePath=true ----

fn quote_c(name: &[u8], quote_path: bool) -> Vec<u8> {
    fn esc(c: u8) -> Option<u8> {
        Some(match c {
            0x07 => b'a',
            0x08 => b'b',
            b'\t' => b't',
            b'\n' => b'n',
            0x0b => b'v',
            0x0c => b'f',
            b'\r' => b'r',
            b'"' => b'"',
            b'\\' => b'\\',
            _ => return None,
        })
    }
    let must =
        |c: u8| c < 0x20 || c == b'"' || c == b'\\' || c == 0x7f || (quote_path && c >= 0x80);
    if !name.iter().any(|&c| must(c)) {
        return name.to_vec();
    }
    let mut out = vec![b'"'];
    for &c in name {
        if must(c) {
            out.push(b'\\');
            match esc(c) {
                Some(e) => out.push(e),
                None => {
                    out.extend_from_slice(&[b'0' + (c >> 6), b'0' + ((c >> 3) & 7), b'0' + (c & 7)])
                }
            }
        } else {
            out.push(c);
        }
    }
    out.push(b'"');
    out
}

#[cfg(unix)]
fn arg_bytes(s: &std::ffi::OsStr) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    s.as_bytes().to_vec()
}
#[cfg(not(unix))]
fn arg_bytes(s: &std::ffi::OsStr) -> Vec<u8> {
    s.to_string_lossy().into_owned().into_bytes()
}
#[cfg(unix)]
fn bytes_path(b: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    PathBuf::from(std::ffi::OsStr::from_bytes(b))
}
#[cfg(not(unix))]
fn bytes_path(b: &[u8]) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(b).into_owned())
}

/// A user-supplied path: repository-relative bytes and whether it is a
/// directory (on disk, or written with a trailing slash).
fn resolve(repo: &Repo, cwd: &Path, given: &[u8]) -> Option<(Vec<u8>, bool)> {
    let trailing = given.last() == Some(&b'/');
    let rel = repo.relative(cwd, &bytes_path(given))?;
    let is_dir = trailing || (!rel.is_empty() && repo.is_dir(&rel));
    Some((rel, is_dir))
}

fn check(g: &Global, args: &[String]) -> ExitCode {
    let (mut verbose, mut non_matching, mut z, mut stdin, mut no_index, mut quiet) =
        (false, false, false, false, false, false);
    let mut paths: Vec<Vec<u8>> = Vec::new();
    let mut opts = true;
    for a in args {
        if opts && a.starts_with('-') && a.len() > 1 {
            match a.as_str() {
                "-v" | "--verbose" => verbose = true,
                "-n" | "--non-matching" => non_matching = true,
                "-z" => z = true,
                "--stdin" => stdin = true,
                "--no-index" => no_index = true,
                "-q" | "--quiet" => quiet = true,
                "--" => opts = false,
                _ => cli::usage_error(format_args!("check: unknown option '{a}'")),
            }
        } else {
            paths.push(arg_bytes(std::ffi::OsStr::new(a)));
        }
    }
    if non_matching && !verbose {
        cli::usage_error("check: --non-matching is only valid with --verbose");
    }
    let (repo, index) = match open(g) {
        Ok(r) => r,
        Err(e) => return die(e),
    };
    let quote_path = repo.config.quote_path.unwrap_or(true);
    if stdin {
        cli::stdin_or_usage(USAGE);
        let mut buf = Vec::new();
        if io::stdin().lock().read_to_end(&mut buf).is_err() {
            return die("cannot read standard input");
        }
        let sep = if z { b'\0' } else { b'\n' };
        for p in buf.split(|&c| c == sep) {
            if !p.is_empty() {
                let mut p = p.to_vec();
                if !z && p.first() == Some(&b'"') {
                    p = unquote_c(&p).unwrap_or(p);
                }
                paths.push(p);
            }
        }
    }
    let out = io::stdout();
    let mut out = io::BufWriter::new(out.lock());
    let mut num_ignored = 0;
    for given in &paths {
        let Some((rel, is_dir)) = resolve(&repo, &g.cwd, given) else {
            return die(format!(
                "{}: is outside repository",
                String::from_utf8_lossy(given)
            ));
        };
        let tracked = !no_index && index.as_ref().is_some_and(|i| i.pathspec_seen(&rel));
        let ig = match repo.load_for(&rel) {
            Ok(ig) => ig,
            Err(e) => return die(e),
        };
        let mut matched = if tracked || rel.is_empty() {
            None
        } else {
            ig.decide(&rel, is_dir).matched
        };
        if !verbose && matched.is_some_and(|m| m.pattern().negative()) {
            matched = None;
        }
        if !quiet && (matched.is_some() || non_matching) {
            let _ = write_check(&mut out, given, matched, verbose, z, quote_path);
        }
        if matched.is_some() {
            num_ignored += 1;
        }
    }
    let _ = out.flush();
    if num_ignored > 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn write_check(
    out: &mut impl Write,
    path: &[u8],
    m: Option<Match<'_>>,
    verbose: bool,
    z: bool,
    qp: bool,
) -> io::Result<()> {
    if z {
        if verbose {
            if let Some(m) = m {
                out.write_all(m.source().as_bytes())?;
                out.write_all(b"\0")?;
                write!(out, "{}\0", m.line())?;
                out.write_all(&m.pattern().display())?;
                out.write_all(b"\0")?;
            } else {
                out.write_all(b"\0\0\0")?;
            }
        }
        out.write_all(path)?;
        out.write_all(b"\0")
    } else {
        if verbose {
            if let Some(m) = m {
                out.write_all(&quote_c(m.source().as_bytes(), qp))?;
                write!(out, ":{}:", m.line())?;
                out.write_all(&m.pattern().display())?;
                out.write_all(b"\t")?;
            } else {
                out.write_all(b"::\t")?;
            }
        }
        out.write_all(&quote_c(path, qp))?;
        out.write_all(b"\n")
    }
}

fn unquote_c(q: &[u8]) -> Option<Vec<u8>> {
    let inner = q.strip_prefix(b"\"")?.strip_suffix(b"\"")?;
    let mut out = Vec::new();
    let mut i = 0;
    while i < inner.len() {
        let c = inner[i];
        if c != b'\\' {
            out.push(c);
            i += 1;
            continue;
        }
        let e = *inner.get(i + 1)?;
        i += 2;
        out.push(match e {
            b'a' => 7,
            b'b' => 8,
            b't' => b'\t',
            b'n' => b'\n',
            b'v' => 0x0b,
            b'f' => 0x0c,
            b'r' => b'\r',
            b'0'..=b'3' => {
                let d = inner.get(i..i + 2)?;
                i += 2;
                (e - b'0') * 64 + (d[0] - b'0') * 8 + (d[1] - b'0')
            }
            o => o,
        });
    }
    Some(out)
}

// ---- why ----

fn show(p: &[u8]) -> String {
    String::from_utf8_lossy(p).into_owned()
}

fn rule(m: &Match<'_>) -> String {
    format!(
        "{}:{}: {}",
        m.source(),
        m.line(),
        show(&m.pattern().display())
    )
}

fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn json_match(m: &Match<'_>) -> String {
    format!(
        "{{\"source\":{},\"line\":{},\"pattern\":{},\"negative\":{}}}",
        json_str(m.source()),
        m.line(),
        json_str(&show(&m.pattern().display())),
        m.pattern().negative()
    )
}

fn why(g: &Global, args: &[String]) -> ExitCode {
    let mut json = false;
    let mut paths = Vec::new();
    for a in args {
        match a.as_str() {
            "--json" => json = true,
            _ => paths.push(arg_bytes(std::ffi::OsStr::new(a))),
        }
    }
    if paths.is_empty() {
        return die("why: no path given");
    }
    let (repo, index) = match open(g) {
        Ok(r) => r,
        Err(e) => return die(e),
    };
    let mut any = false;
    let mut out = String::new();
    for given in &paths {
        let Some((rel, is_dir)) = resolve(&repo, &g.cwd, given) else {
            return die(format!("{}: is outside repository", show(given)));
        };
        let ig = match repo.load_for(&rel) {
            Ok(ig) => ig,
            Err(e) => return die(e),
        };
        let tracked = index
            .as_ref()
            .is_some_and(|i| i.tracked(&rel, is_dir, ig.ignore_case()));
        let ex = ig.explain(&rel, is_dir);
        any |= ex.decision.is_ignored() && !tracked;
        if json {
            out.push_str(&why_json(&rel, is_dir, tracked, &ex));
            out.push('\n');
        } else {
            out.push_str(&why_text(&ig, &rel, is_dir, tracked, &ex));
        }
    }
    print!("{out}");
    if any {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn why_json(rel: &[u8], is_dir: bool, tracked: bool, ex: &Explanation<'_>) -> String {
    let d = &ex.decision;
    let levels: Vec<String> = ex
        .levels
        .iter()
        .map(|l| {
            format!(
                "{{\"path\":{},\"dir\":{},\"matches\":[{}]}}",
                json_str(&show(&rel[..l.len])),
                l.is_dir,
                l.matches
                    .iter()
                    .map(json_match)
                    .collect::<Vec<_>>()
                    .join(",")
            )
        })
        .collect();
    format!(
        "{{\"path\":{},\"dir\":{},\"tracked\":{},\"ignored\":{},\"decided_by\":{},\"excluded_dir\":{},\"levels\":[{}],\"unreachable\":[{}]}}",
        json_str(&show(rel)),
        is_dir,
        tracked,
        d.is_ignored() && !tracked,
        d.matched.as_ref().map_or("null".into(), json_match),
        d.excluded_dir
            .map_or("null".into(), |k| json_str(&show(&rel[..k]))),
        levels.join(","),
        ex.unreachable
            .iter()
            .map(json_match)
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn why_text(ig: &Ignore, rel: &[u8], is_dir: bool, tracked: bool, ex: &Explanation<'_>) -> String {
    let d: &Decision<'_> = &ex.decision;
    let name = format!("{}{}", show(rel), if is_dir { "/" } else { "" });
    let mut s = String::new();
    let verdict = if tracked {
        "tracked (ignore rules do not apply)"
    } else if d.is_ignored() {
        "ignored"
    } else {
        "not ignored"
    };
    s.push_str(&format!("{name}: {verdict}\n"));
    if tracked {
        s.push_str("  git tracks this path, so no ignore rule affects it.\n");
        if d.is_ignored() {
            s.push_str(&format!(
                "  it would be ignored by {}; run `git rm --cached` to stop tracking it.\n",
                rule(d.matched.as_ref().unwrap())
            ));
        }
        return s;
    }
    match (d.matched, d.excluded_dir) {
        (Some(m), Some(k)) => {
            let dir = show(&rel[..k]);
            s.push_str(&format!(
                "  the directory {dir}/ is excluded by {}\n",
                rule(&m)
            ));
            if let Some(l) = ex.levels.iter().find(|l| l.len == k) {
                for o in l.matches.iter().skip(1) {
                    s.push_str(&format!("    overrides {} for {dir}/\n", rule(o)));
                }
            }
            s.push_str("  git does not look inside an excluded directory, so everything below it is ignored");
            if ex.unreachable.is_empty() {
                s.push_str(".\n");
            } else {
                s.push_str(";\n  these rules match the path but are never applied:\n");
                for u in &ex.unreachable {
                    let never_read = ig.dir_list(&u.list.base).is_some()
                        && u.list.base.len() > k
                        && rel.starts_with(&u.list.base[..u.list.base.len() - 1]);
                    s.push_str(&format!(
                        "    {}{}\n",
                        rule(u),
                        if never_read {
                            "   (this file is never read)"
                        } else {
                            ""
                        }
                    ));
                }
                if ex.unreachable.iter().any(|u| u.pattern().negative()) {
                    let p = show(&m.pattern().display());
                    let fix = if m.pattern().dir_only() {
                        format!("{}*", p)
                    } else {
                        format!("{}/*", p)
                    };
                    s.push_str(&format!(
                        "  to re-include something inside {dir}/, exclude its contents instead of the directory:\n    change `{p}` to `{fix}` (and re-include any subdirectory on the way down)\n"
                    ));
                }
            }
        }
        (Some(m), None) => {
            let what = if m.pattern().negative() {
                "re-included by"
            } else {
                "matched by"
            };
            s.push_str(&format!("  {what} {}\n", rule(&m)));
        }
        (None, _) => s.push_str("  no pattern matches it.\n"),
    }
    // ancestors that were checked and matched something
    for l in &ex.levels {
        // the excluded directory was explained above
        if l.matches.is_empty() || d.excluded_dir == Some(l.len) {
            continue;
        }
        let p = format!("{}{}", show(&rel[..l.len]), if l.is_dir { "/" } else { "" });
        let first = &l.matches[0];
        if l.len < rel.len() {
            s.push_str(&format!(
                "  {p}: {} by {}\n",
                if first.pattern().negative() {
                    "re-included"
                } else {
                    "excluded"
                },
                rule(first)
            ));
        }
        for o in &l.matches[1..] {
            s.push_str(&format!("    overrides {} for {p}\n", rule(o)));
        }
    }
    s
}

// ---- ls ----

fn ls(g: &Global, args: &[String]) -> ExitCode {
    let (mut ignored, mut z, mut directory) = (false, false, false);
    for a in args {
        match a.as_str() {
            "-i" | "--ignored" => ignored = true,
            "-z" => z = true,
            "--directory" => directory = true,
            _ => cli::usage_error(format_args!("ls: unknown option '{a}'")),
        }
    }
    let (repo, index) = match open(g) {
        Ok(r) => r,
        Err(e) => return die(e),
    };
    let quote_path = repo.config.quote_path.unwrap_or(true);
    let icase = repo.base.ignore_case();
    let out = io::stdout();
    let mut out = io::BufWriter::new(out.lock());
    let mut err = None;
    let r = repo.walk(ignored && !directory, &mut |p, is_dir, d| {
        if index.as_ref().is_some_and(|i| i.tracked(p, is_dir, icase)) {
            return;
        }
        if is_dir && !directory && !ignored {
            // an untracked directory git does not enter: only when it is a nested repository
        }
        if d.is_ignored() == ignored {
            let mut name = p.to_vec();
            if is_dir {
                name.push(b'/');
            }
            let r = if z {
                out.write_all(&name).and_then(|_| out.write_all(b"\0"))
            } else {
                out.write_all(&quote_c(&name, quote_path))
                    .and_then(|_| out.write_all(b"\n"))
            };
            if let Err(e) = r {
                err = Some(e);
            }
        }
    });
    let _ = out.flush();
    if let Err(e) = r.and(err.map_or(Ok(()), Err)) {
        return die(e);
    }
    ExitCode::SUCCESS
}

// ---- glob ----

fn glob(g: &Global, args: &[String]) -> ExitCode {
    use ignorespec::glob::{FsTree, Options, expand};
    let mut opts = Options::default();
    let (mut z, mut filter) = (false, None::<bool>);
    let mut words: Vec<Vec<u8>> = Vec::new();
    let mut take_opts = true;
    for a in args {
        if take_opts && a.starts_with("--") || take_opts && a == "-z" {
            match a.as_str() {
                "--dotglob" => opts.dotglob = true,
                "--nocaseglob" => opts.nocaseglob = true,
                "--no-globstar" => opts.globstar = false,
                "-z" => z = true,
                "--exclude-standard" => filter = Some(false),
                "--ignored" => filter = Some(true),
                "--" => take_opts = false,
                _ => cli::usage_error(format_args!("glob: unknown option '{a}'")),
            }
        } else {
            words.push(arg_bytes(std::ffi::OsStr::new(a)));
        }
    }
    let tree = FsTree::new(&g.cwd);
    let mut paths: Vec<Vec<u8>> = Vec::new();
    for w in &words {
        paths.extend(expand(w, opts, &tree));
    }
    if let Some(keep_ignored) = filter {
        let (repo, index) = match open(g) {
            Ok(r) => r,
            Err(e) => return die(e),
        };
        let mut kept = Vec::with_capacity(paths.len());
        for p in paths {
            let ignored = match resolve(&repo, &g.cwd, &p) {
                Some((rel, is_dir)) if !rel.is_empty() => {
                    let tracked = index.as_ref().is_some_and(|i| i.pathspec_seen(&rel));
                    let ig = match repo.load_for(&rel) {
                        Ok(ig) => ig,
                        Err(e) => return die(e),
                    };
                    !tracked && ig.decide(&rel, is_dir).is_ignored()
                }
                _ => false,
            };
            if ignored == keep_ignored {
                kept.push(p);
            }
        }
        paths = kept;
    }
    let out = io::stdout();
    let mut out = io::BufWriter::new(out.lock());
    for p in &paths {
        let _ = out
            .write_all(p)
            .and_then(|_| out.write_all(if z { b"\0" } else { b"\n" }));
    }
    let _ = out.flush();
    ExitCode::SUCCESS
}

fn conform_glob(files: &[String]) -> ExitCode {
    let (mut n, mut bad) = (0usize, 0usize);
    for f in files {
        let text = match std::fs::read_to_string(f) {
            Ok(t) => t,
            Err(e) => return die(format!("{f}: {e}")),
        };
        let cases = match ignorespec::case::GlobCase::parse_many(&text) {
            Ok(c) => c,
            Err(e) => return die(format!("{f}: {e}")),
        };
        for c in &cases {
            n += 1;
            if let Some(e) = c.check() {
                bad += 1;
                println!("{e}");
            }
        }
    }
    println!("glob cases {n}, mismatching cases {bad}");
    if bad == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

// ---- conform ----

fn conform(files: &[String]) -> ExitCode {
    let (mut n, mut bad, mut paths) = (0usize, 0usize, 0usize);
    let stdin;
    let inputs: Vec<(String, String)> = if files.is_empty() || files == ["-"] {
        cli::stdin_or_usage(USAGE);
        let mut s = String::new();
        let _ = io::stdin().lock().read_to_string(&mut s);
        stdin = s;
        vec![("-".into(), stdin)]
    } else {
        let mut v = Vec::new();
        for f in files {
            match std::fs::read_to_string(f) {
                Ok(t) => v.push((f.clone(), t)),
                Err(e) => return die(format!("{f}: {e}")),
            }
        }
        v
    };
    for (f, text) in &inputs {
        let cases = match Case::parse_many(text) {
            Ok(c) => c,
            Err(e) => return die(format!("{f}: {e}")),
        };
        for c in &cases {
            n += 1;
            paths += c.universe().len();
            let errs = c.check();
            if !errs.is_empty() {
                bad += 1;
                for e in errs.iter().take(5) {
                    println!("{e}");
                }
            }
        }
    }
    println!("cases {n}, paths {paths}, mismatching cases {bad}");
    if bad == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
