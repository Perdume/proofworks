//! `globdiff`: does this glob pattern match this path, per tool?
//!
//!   globdiff [compare] [OPTIONS] PATTERN PATH...    every dialect side by side
//!   globdiff match -d DIALECT [OPTIONS] PATTERN PATH...
//!   globdiff list -d DIALECT [OPTIONS] -f FILE PATH...
//!   globdiff list -d gha --filter KEY (-f FILE | -p PATTERN...) PATH...
//!   globdiff dialects [--json]
//!
//! Exit status: 0 yes (compare: the dialects agree; match/list: every path
//! is selected), 1 no, 2 usage error or a question globdiff cannot answer.

#![forbid(unsafe_code)]

#[path = "../cli_std.rs"]
mod cli;

use globdiff::{compare, dialect, matches, Dialect, Options, PatternError, PatternList, TABLE};
use std::io::{self, Write};
use std::process::ExitCode;

const USAGE: &str = "globdiff: does this glob pattern match this path, per tool

Usage:
  globdiff [compare] [OPTIONS] PATTERN PATH...
        answer for every dialect; exit 0 when the answering dialects agree
  globdiff match -d DIALECT [OPTIONS] PATTERN PATH...
        one dialect; exit 0 when every PATH matches
  globdiff list -d DIALECT [OPTIONS] (-f FILE | -p PATTERN...) PATH...
        a pattern file with the dialect's list rule (gitignore,
        dockerignore, gha: the last matching line decides, `!` re-includes;
        codeowners: the file, the last matching line decides, a line
        without owners unowns; others: any line matches)
  globdiff list -d gha --filter KEY (-f FILE | -p PATTERN...) PATH...
        does a workflow with this filter run for a push that changed these
        PATHs (KEY paths, paths-ignore) or for this ref (branches,
        branches-ignore, tags, tags-ignore)? exit 0 when it runs
  globdiff dialects [--json]
        the dialects, their versions and options

Options:
  -d, --dialect IDS   dialects to ask, comma-separated (default: all)
      --dot           match names starting with `.` (minimatch/picomatch dot,
                      bash dotglob, Python glob include_hidden)
      --nocase        ignore case (nocase, nocaseglob, core.ignoreCase,
                      pathlib case_sensitive=False)
      --match-base    a pattern without `/` matches the last path component
                      (minimatch/picomatch matchBase)
      --posix         picomatch `posix: true`, as fast-glob and tinyglobby pass
                      it: `[!a]` means not-a (picomatch's default reads it
                      as `!` or `a`)
      --dir           PATH is a directory (a trailing `/` says the same)
      --stdin         also read PATHs from standard input, one per line (with
                      no PATH operand they are read from it anyway)
      --json          one JSON object per PATH (JSON Lines): `input` the path,
                      `ok` the exit-0 condition for it, then the answers
  -f, --file FILE     (list) the pattern file, one pattern per line (gha:
                      blank lines are skipped)
  -p, --pattern PAT   (list) a pattern; repeatable
      --filter KEY    (list -d gha) the workflow key the patterns are under
  -h, --help          this help
  -V, --version       the version

Exit status: 0 yes, 1 no, 2 usage error or a pattern a dialect cannot model.
";

fn usage_error(msg: &str) -> ExitCode {
    cli::usage_error(msg)
}

#[derive(Default)]
struct Args {
    dialects: Option<Vec<Dialect>>,
    opts: Options,
    stdin: bool,
    json: bool,
    file: Option<String>,
    patterns: Vec<String>,
    filter: Option<String>,
    rest: Vec<String>,
}

fn parse(argv: &[String], list_mode: bool) -> Result<Args, String> {
    let mut a = Args::default();
    let mut i = 0;
    let mut only_operands = false;
    while i < argv.len() {
        let s = argv[i].as_str();
        if only_operands || !s.starts_with('-') || s == "-" {
            a.rest.push(argv[i].clone());
            i += 1;
            continue;
        }
        let (flag, inline) = match s.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f, Some(v.to_string())),
            _ => (s, None),
        };
        let mut value = |name: &str| -> Result<String, String> {
            if let Some(v) = inline.clone() {
                return Ok(v);
            }
            i += 1;
            argv.get(i).cloned().ok_or_else(|| format!("option '{name}' needs a value"))
        };
        match flag {
            "--" => only_operands = true,
            "-d" | "--dialect" => {
                let v = value(flag)?;
                let mut ds = Vec::new();
                for id in v.split(',').filter(|x| !x.is_empty()) {
                    ds.push(Dialect::from_id(id).ok_or_else(|| {
                        format!("unknown dialect '{id}' (see 'globdiff dialects')")
                    })?);
                }
                a.dialects = Some(ds);
            }
            "--dot" => a.opts.dot = true,
            "--nocase" => a.opts.nocase = true,
            "--match-base" => a.opts.match_base = true,
            "--posix" => a.opts.posix = true,
            "--dir" => a.opts.is_dir = true,
            "--stdin" => a.stdin = true,
            "--json" => a.json = true,
            "-f" | "--file" if list_mode => a.file = Some(value(flag)?),
            "-p" | "--pattern" if list_mode => a.patterns.push(value(flag)?),
            "--filter" if list_mode => {
                let v = value(flag)?;
                const KEYS: [&str; 6] =
                    ["paths", "paths-ignore", "branches", "branches-ignore", "tags", "tags-ignore"];
                if !KEYS.contains(&v.as_str()) {
                    return Err(format!("unknown filter '{v}' ({})", KEYS.join(", ")));
                }
                a.filter = Some(v);
            }
            _ => return Err(format!("unknown option '{s}'")),
        }
        i += 1;
    }
    Ok(a)
}

fn json_str(out: &mut String, s: &str) {
    out.push_str(&cli::json_str(s));
}

fn json_opts(out: &mut String, o: &Options) {
    out.push_str(&format!(
        "{{\"dot\":{},\"nocase\":{},\"match_base\":{},\"posix\":{},\"dir\":{}}}",
        o.dot, o.nocase, o.match_base, o.posix, o.is_dir
    ));
}

fn json_result(out: &mut String, d: Dialect, r: &Result<bool, PatternError>) {
    out.push_str("{\"dialect\":");
    json_str(out, d.id());
    out.push_str(",\"name\":");
    json_str(out, d.name());
    match r {
        Ok(b) => out.push_str(&format!(",\"match\":{b}")),
        Err(PatternError::Rejected(m)) => {
            out.push_str(",\"rejected\":");
            json_str(out, m);
        }
        Err(PatternError::Unsupported(m)) => {
            out.push_str(",\"unsupported\":");
            json_str(out, m);
        }
    }
    out.push('}');
}

fn answer_text(r: &Result<bool, PatternError>) -> (String, String) {
    match r {
        Ok(true) => ("yes".into(), String::new()),
        Ok(false) => ("no".into(), String::new()),
        Err(PatternError::Rejected(m)) => ("throws".into(), m.clone()),
        Err(PatternError::Unsupported(m)) => ("n/a".into(), m.clone()),
    }
}

/// The PATH operands; with none (or with `--stdin`), one path per line of
/// standard input (a terminal gets the usage instead, CLI.md).
fn paths(a: &Args) -> Result<Vec<String>, String> {
    let mut v: Vec<String> = a.rest.clone();
    if a.stdin || v.is_empty() {
        for line in cli::read_stdin_text(USAGE).split('\n') {
            let line = line.strip_suffix('\r').unwrap_or(line);
            if !line.is_empty() {
                v.push(line.to_string());
            }
        }
    }
    Ok(v)
}

fn cmd_compare(argv: &[String]) -> ExitCode {
    let a = match parse(argv, false) {
        Ok(a) => a,
        Err(e) => return usage_error(&e),
    };
    if a.rest.is_empty() {
        return usage_error("missing PATTERN");
    }
    let pattern = a.rest[0].clone();
    let rest = Args { rest: a.rest[1..].to_vec(), ..a };
    let paths = match paths(&rest) {
        Ok(p) if !p.is_empty() => p,
        Ok(_) => return usage_error("missing PATH"),
        Err(e) => return usage_error(&e),
    };
    let wanted = rest.dialects.clone();
    let mut all_agree = true;
    let mut out = io::stdout().lock();
    for path in &paths {
        let results: Vec<(Dialect, Result<bool, PatternError>)> = compare(&pattern, path, &rest.opts)
            .into_iter()
            .filter(|(d, _)| wanted.as_ref().is_none_or(|w| w.contains(d)))
            .collect();
        let answers: Vec<bool> = results.iter().filter_map(|(_, r)| r.as_ref().ok().copied()).collect();
        let agree = answers.windows(2).all(|w| w[0] == w[1]);
        all_agree &= agree;
        if rest.json {
            let mut s = String::from("{\"input\":");
            json_str(&mut s, path);
            s.push_str(&format!(",\"ok\":{agree},\"pattern\":"));
            json_str(&mut s, &pattern);
            s.push_str(",\"path\":");
            json_str(&mut s, path);
            s.push_str(",\"options\":");
            json_opts(&mut s, &rest.opts);
            s.push_str(",\"results\":[");
            for (k, (d, r)) in results.iter().enumerate() {
                if k > 0 {
                    s.push(',');
                }
                json_result(&mut s, *d, r);
            }
            s.push_str(&format!("],\"agree\":{agree}}}"));
            let _ = writeln!(out, "{s}");
            continue;
        }
        let _ = writeln!(out, "{pattern}  vs  {path}");
        for (d, r) in &results {
            let (ans, why) = answer_text(r);
            let row = dialect::row(*d);
            if why.is_empty() {
                let _ = writeln!(out, "  {ans:<7}{:<14}{}", row.id, row.name);
            } else {
                let _ = writeln!(out, "  {ans:<7}{:<14}{}: {why}", row.id, row.name);
            }
        }
        let _ = writeln!(out, "  => {}", if agree { "agree" } else { "DIFFER" });
    }
    ExitCode::from(if all_agree { 0 } else { 1 })
}

fn one_dialect(a: &Args) -> Result<Dialect, String> {
    match a.dialects.as_deref() {
        Some([d]) => Ok(*d),
        Some(_) => Err("give exactly one dialect with -d".into()),
        None => Err("missing -d DIALECT".into()),
    }
}

fn cmd_match(argv: &[String]) -> ExitCode {
    let a = match parse(argv, false) {
        Ok(a) => a,
        Err(e) => return usage_error(&e),
    };
    let d = match one_dialect(&a) {
        Ok(d) => d,
        Err(e) => return usage_error(&e),
    };
    if a.rest.is_empty() {
        return usage_error("missing PATTERN");
    }
    let pattern = a.rest[0].clone();
    let rest = Args { rest: a.rest[1..].to_vec(), ..a };
    let paths = match paths(&rest) {
        Ok(p) if !p.is_empty() => p,
        Ok(_) => return usage_error("missing PATH"),
        Err(e) => return usage_error(&e),
    };
    let mut code = 0u8;
    let mut out = io::stdout().lock();
    for path in &paths {
        let r = matches(d, &pattern, path, &rest.opts);
        match &r {
            Ok(true) => {}
            Ok(false) | Err(PatternError::Rejected(_)) => code = code.max(1),
            Err(PatternError::Unsupported(_)) => code = 2,
        }
        if rest.json {
            let mut s = String::from("{\"input\":");
            json_str(&mut s, path);
            s.push_str(&format!(",\"ok\":{},\"pattern\":", r == Ok(true)));
            json_str(&mut s, &pattern);
            s.push_str(",\"path\":");
            json_str(&mut s, path);
            s.push_str(",\"options\":");
            json_opts(&mut s, &rest.opts);
            s.push_str(",\"result\":");
            json_result(&mut s, d, &r);
            s.push('}');
            let _ = writeln!(out, "{s}");
        } else {
            let (ans, why) = answer_text(&r);
            if why.is_empty() {
                let _ = writeln!(out, "{ans}\t{path}");
            } else {
                let _ = writeln!(out, "{ans}\t{path}\t{why}");
            }
        }
    }
    ExitCode::from(code)
}

fn cmd_list(argv: &[String]) -> ExitCode {
    let a = match parse(argv, true) {
        Ok(a) => a,
        Err(e) => return usage_error(&e),
    };
    let d = match one_dialect(&a) {
        Ok(d) => d,
        Err(e) => return usage_error(&e),
    };
    let mut patterns = a.patterns.clone();
    if let Some(f) = &a.file {
        match std::fs::read_to_string(f) {
            Ok(text) => {
                for line in text.split('\n') {
                    patterns.push(line.strip_suffix('\r').unwrap_or(line).to_string());
                }
                if text.ends_with('\n') {
                    patterns.pop();
                }
            }
            Err(e) => cli::fatal(format_args!("{f}: {e}")),
        }
        if d == Dialect::GithubActions {
            // A YAML list has no blank items; a blank line in the file is
            // layout, not the empty pattern GitHub refuses.
            patterns.retain(|p| !p.is_empty());
        }
    }
    if patterns.is_empty() {
        return usage_error("list needs -f FILE or -p PATTERN");
    }
    let paths = match paths(&a) {
        Ok(p) if !p.is_empty() => p,
        Ok(_) => return usage_error("missing PATH"),
        Err(e) => return usage_error(&e),
    };
    if let Some(key) = &a.filter {
        if d != Dialect::GithubActions {
            return usage_error("--filter needs -d gha");
        }
        return cmd_filter(key, &patterns, &paths, a.json);
    }
    let list = PatternList::new(d, &patterns);
    let mut code = 0u8;
    let mut out = io::stdout().lock();
    for path in &paths {
        match list.decide(path, &a.opts) {
            Ok(dec) => {
                if !dec.selected {
                    code = code.max(1);
                }
                if a.json {
                    let mut s = String::from("{\"input\":");
                    json_str(&mut s, path);
                    s.push_str(&format!(",\"ok\":{},\"path\":", dec.selected));
                    json_str(&mut s, path);
                    s.push_str(&format!(",\"selected\":{}", dec.selected));
                    if let Some(k) = dec.by {
                        s.push_str(&format!(",\"line\":{},\"pattern\":", k + 1));
                        json_str(&mut s, &patterns[k]);
                    }
                    if let (Some(n), Some(k)) = (dec.via_parent, dec.by) {
                        // via_parent is the byte length of the excluded
                        // ancestor directory within the path; `by` is the
                        // line that excluded it.
                        s.push_str(",\"excluded_parent\":");
                        json_str(&mut s, path.get(..n).unwrap_or(path));
                        s.push_str(&format!(",\"excluded_parent_line\":{}", k + 1));
                    }
                    s.push('}');
                    let _ = writeln!(out, "{s}");
                } else {
                    let why = match (dec.by, dec.via_parent) {
                        (Some(k), Some(n)) => format!(
                            "\tparent directory {}/ excluded by line {}: {}",
                            path.get(..n).unwrap_or(path),
                            k + 1,
                            patterns[k]
                        ),
                        (Some(k), None) => format!("\tline {}: {}", k + 1, patterns[k]),
                        (None, _) => String::new(),
                    };
                    let _ = writeln!(out, "{}\t{path}{why}", if dec.selected { "yes" } else { "no" });
                }
            }
            Err(e) => {
                code = 2;
                if a.json {
                    let mut s = String::from("{\"input\":");
                    json_str(&mut s, path);
                    s.push_str(",\"ok\":false,\"error\":");
                    json_str(&mut s, &e.to_string());
                    s.push('}');
                    let _ = writeln!(out, "{s}");
                } else {
                    let (ans, why) = answer_text(&Err(e));
                    let _ = writeln!(out, "{ans}\t{path}\t{why}");
                }
            }
        }
    }
    ExitCode::from(code)
}

/// `input` of a `--filter` answer: the changed files of the push (an array,
/// CLI.md: several inputs, one result) or the ref name.
fn json_input(s: &mut String, key: &str, g: &[&str]) {
    if key.starts_with("paths") {
        s.push('[');
        for (k, p) in g.iter().enumerate() {
            if k > 0 {
                s.push(',');
            }
            json_str(s, p);
        }
        s.push(']');
    } else {
        json_str(s, g[0]);
    }
}

/// `list -d gha --filter KEY`: one answer for the push (paths) or per ref.
fn cmd_filter(key: &str, patterns: &[String], paths: &[String], json: bool) -> ExitCode {
    let ignore = key.ends_with("-ignore");
    let mut out = io::stdout().lock();
    // A push changes several files at once; a ref is one name per push.
    let groups: Vec<Vec<&str>> = if key.starts_with("paths") {
        vec![paths.iter().map(String::as_str).collect()]
    } else {
        paths.iter().map(|p| vec![p.as_str()]).collect()
    };
    let list = PatternList::new(Dialect::GithubActions, patterns);
    let o = Options::default();
    let mut code = 0u8;
    for g in &groups {
        match dialect::gha::triggers(patterns, ignore, g) {
            Ok(runs) => {
                if !runs {
                    code = code.max(1);
                }
                if json {
                    let mut s = String::from("{\"input\":");
                    json_input(&mut s, key, g);
                    s.push_str(&format!(",\"ok\":{runs},\"filter\":"));
                    json_str(&mut s, key);
                    s.push_str(&format!(",\"runs\":{runs}}}"));
                    let _ = writeln!(out, "{s}");
                    continue;
                }
                for p in g {
                    // triggers() succeeded, so every pattern compiles.
                    let (sel, why) = match list.decide(p, &o) {
                        Ok(dec) => (
                            dec.selected,
                            dec.by.map(|k| format!("\tline {}: {}", k + 1, patterns[k])).unwrap_or_default(),
                        ),
                        Err(_) => (false, String::new()),
                    };
                    let word = match (ignore, sel) {
                        (false, true) => "included",
                        (false, false) => "not included",
                        (true, true) => "ignored",
                        (true, false) => "not ignored",
                    };
                    let _ = writeln!(out, "{word}\t{p}{why}");
                }
                let _ = writeln!(out, "=> {} ({key})", if runs { "runs" } else { "does not run" });
            }
            Err(e) => {
                code = 2;
                if json {
                    let mut s = String::from("{\"input\":");
                    json_input(&mut s, key, g);
                    s.push_str(",\"ok\":false,\"error\":");
                    json_str(&mut s, &e.to_string());
                    s.push('}');
                    let _ = writeln!(out, "{s}");
                } else {
                    let (ans, why) = answer_text(&Err(e));
                    let _ = writeln!(out, "{ans}\t{}\t{why}", g.join(" "));
                }
            }
        }
    }
    ExitCode::from(code)
}

fn cmd_dialects(argv: &[String]) -> ExitCode {
    let json = match argv {
        [] => false,
        [x] if x == "--json" => true,
        _ => return usage_error("dialects takes only --json"),
    };
    let mut out = io::stdout().lock();
    for row in TABLE {
        let list = match row.list {
            globdiff::ListRule::LastMatchWins => "last-match-wins",
            globdiff::ListRule::AnyMatches => "any-matches",
        };
        if json {
            let mut s = String::from("{\"id\":");
            json_str(&mut s, row.id);
            s.push_str(",\"name\":");
            json_str(&mut s, row.name);
            s.push_str(",\"used_by\":");
            json_str(&mut s, row.used_by);
            s.push_str(",\"options\":[");
            for (k, o) in row.options.iter().enumerate() {
                if k > 0 {
                    s.push(',');
                }
                json_str(&mut s, o);
            }
            s.push_str("],\"list\":");
            json_str(&mut s, list);
            s.push('}');
            let _ = writeln!(out, "{s}");
        } else {
            let opts = if row.options.is_empty() { "-".to_string() } else { row.options.join(",") };
            let _ = writeln!(out, "{:<14}{:<30}{:<29}{}", row.id, row.name, opts, row.used_by);
        }
    }
    ExitCode::SUCCESS
}

pub fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let argv: Vec<String> = cli::args().skip(1).collect();
    if argv.is_empty() {
        cli::stdin_or_usage(USAGE);
        return usage_error("missing PATTERN");
    }
    match argv[0].as_str() {
        "help" => {
            print!("{}", cli::usage_text(USAGE));
            ExitCode::SUCCESS
        }
        "compare" => cmd_compare(&argv[1..]),
        "match" => cmd_match(&argv[1..]),
        "list" => cmd_list(&argv[1..]),
        "dialects" => cmd_dialects(&argv[1..]),
        _ => cmd_compare(&argv),
    }
}
