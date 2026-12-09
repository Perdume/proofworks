//! Glob patterns: whether a list of patterns selects each path, in each
//! tool that reads globs.
//!
//! - `glob_match`: for an ordered list of patterns (or a pattern file such
//!   as `.gitignore`, `.dockerignore`, `CODEOWNERS` or `.editorconfig`, read
//!   from the project) and a list of paths, each dialect's verdict under the
//!   dialect's own list rule (the last matching line decides in gitignore,
//!   `.dockerignore`, GitHub Actions filters and CODEOWNERS; elsewhere any
//!   pattern matches), the pattern that decided, the paths on which the
//!   dialects disagree grouped by how they split, and for a GitHub Actions
//!   filter whether the workflow runs. A file name picks its dialect.
//!
//! Engine: `globdiff` (minimatch 9/10/11 and picomatch 2/4 ported from
//! their JavaScript sources, bash 5.3 and git 2.56 through `ignorespec`,
//! EditorConfig core through `ecfg`, CPython's `fnmatch` / `pathlib` /
//! `glob`, Go's `path.Match` / `filepath.Match`, BuildKit's `.dockerignore`
//! reading, and GitHub's filter and CODEOWNERS matchers recorded on
//! github.com), checked against the real programs on its recorded corpora;
//! this tool's tests replay those recordings through the tool, compare
//! `.gitignore` files read through the tool with git, and multi-line
//! `.dockerignore` files with BuildKit's reader.

use crate::root::{read_file, Root, ROOT_DESCRIPTION};
use crate::val::{arr, b, get, get_bool, get_str, get_strings, n, null, obj, opt_s, plural, s};
use globdiff::dialect::{self as gd, ListRule};
use globdiff::{Dialect, Options, PatternError, PatternList};
use mcpserve::{Json, Tool, ToolResult};

/// The tools of this group, in the order clients list them.
pub fn tools() -> Vec<Tool> {
    vec![glob_match()]
}

/// Most patterns (or pattern-file lines) in one call.
pub const MAX_PATTERNS: usize = 1000;
/// Most paths in one call.
pub const MAX_PATHS: usize = 1000;
/// Longest pattern or path, in characters.
pub const MAX_CHARS: usize = 4096;
/// Most pattern × path pairs one dialect is asked in one call.
pub const MAX_PAIRS: usize = 50_000;
/// Paths named in the summary sentence.
const MAX_NAMED: usize = 4;
/// Dialects named for one side of a split in the summary.
const MAX_NAMED_DIALECTS: usize = 6;
/// Paths listed per split.
pub const MAX_SPLIT_PATHS: usize = 20;
/// Longest pattern or path quoted in a sentence.
const MAX_QUOTE: usize = 80;
/// A call stops with an error after this long (checked between matches).
pub const DEADLINE: std::time::Duration = std::time::Duration::from_secs(20);

// ---------------------------------------------------------------------------
// GitHub Actions filters
// ---------------------------------------------------------------------------

/// The workflow key a GitHub Actions pattern list is under.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filter {
    Paths,
    PathsIgnore,
    Branches,
    BranchesIgnore,
    Tags,
    TagsIgnore,
}

impl Filter {
    pub const ALL: [Filter; 6] =
        [Filter::Paths, Filter::PathsIgnore, Filter::Branches, Filter::BranchesIgnore, Filter::Tags, Filter::TagsIgnore];

    pub fn name(self) -> &'static str {
        match self {
            Filter::Paths => "paths",
            Filter::PathsIgnore => "paths-ignore",
            Filter::Branches => "branches",
            Filter::BranchesIgnore => "branches-ignore",
            Filter::Tags => "tags",
            Filter::TagsIgnore => "tags-ignore",
        }
    }

    pub fn from_name(name: &str) -> Option<Filter> {
        Filter::ALL.into_iter().find(|f| f.name() == name)
    }

    /// The `-ignore` keys: the workflow runs when some entry is not selected.
    pub fn ignore(self) -> bool {
        matches!(self, Filter::PathsIgnore | Filter::BranchesIgnore | Filter::TagsIgnore)
    }

    /// `paths` keys judge one push with all its changed files; the others
    /// judge each ref name on its own.
    pub fn per_push(self) -> bool {
        matches!(self, Filter::Paths | Filter::PathsIgnore)
    }
}

// ---------------------------------------------------------------------------
// file names
// ---------------------------------------------------------------------------

/// What a file name says about how its patterns are read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileKind {
    /// The dialect of the program that reads the file.
    pub dialect: Dialect,
    /// What the paths are relative to.
    pub relative_to: String,
    /// The file is a list of patterns this tool can read (a workflow is YAML:
    /// its patterns must be given).
    pub readable: bool,
}

/// Split a `/`-separated file path into its directory (with a trailing
/// `/`, or empty) and its last component.
fn split_file(file: &str) -> (String, String) {
    let f = file.replace('\\', "/");
    let f = f.trim_start_matches("./");
    match f.rfind('/') {
        Some(k) => (f[..=k].to_string(), f[k + 1..].to_string()),
        None => (String::new(), f.to_string()),
    }
}

fn dir_phrase(dir: &str, what: &str) -> String {
    if dir.is_empty() {
        format!("the directory that holds the {what}")
    } else {
        format!("{dir} (the directory that holds the {what})")
    }
}

/// The dialect of a pattern file, from its name.
pub fn file_kind(file: &str) -> Result<FileKind, String> {
    let (dir, base) = split_file(file);
    let full = format!("{dir}{base}");
    let kind = |dialect, relative_to: String, readable| Ok(FileKind { dialect, relative_to, readable });
    if base == ".gitignore" {
        return kind(Dialect::Gitignore, dir_phrase(&dir, ".gitignore"), true);
    }
    if full == "info/exclude" || full.ends_with("/info/exclude") {
        let top = full.strip_suffix(".git/info/exclude").unwrap_or("");
        let top = if top.is_empty() || top.ends_with('/') { top } else { "" };
        let rel = if top.is_empty() { "the top of the working tree".to_string() } else { format!("{top} (the top of the working tree)") };
        return kind(Dialect::Gitignore, rel, true);
    }
    if base == ".dockerignore" {
        return kind(Dialect::Dockerignore, format!("the build context: {}", dir_phrase(&dir, ".dockerignore")), true);
    }
    if base.ends_with(".dockerignore") {
        return kind(
            Dialect::Dockerignore,
            "the build context (BuildKit reads <Dockerfile>.dockerignore next to the Dockerfile and applies it to the context)".into(),
            true,
        );
    }
    if base == "CODEOWNERS" {
        return kind(Dialect::Codeowners, "the top of the repository".into(), true);
    }
    if base == ".editorconfig" {
        return kind(Dialect::EditorConfig, dir_phrase(&dir, ".editorconfig"), true);
    }
    if (full.starts_with(".github/workflows/") || full.contains("/.github/workflows/"))
        && (base.ends_with(".yml") || base.ends_with(".yaml"))
    {
        return kind(
            Dialect::GithubActions,
            "the top of the repository for paths filters; ref names (main, v1.2) for branches and tags".into(),
            false,
        );
    }
    Err(match base.as_str() {
        ".prettierignore" | ".eslintignore" => format!(
            "{base} is read by the npm package `ignore` (node-ignore), which this tool does not model; for git's reading of the same lines pass dialects [\"gitignore\"]"
        ),
        ".npmignore" | "package.json" => format!(
            "npm reads {base} with npm-packlist (ignore-walk over minimatch), whose list rules are not modelled; pass dialects (for example [\"minimatch9\"], the minimatch npm 10 bundles) to see how single patterns match"
        ),
        ".containerignore" => "Podman and Buildah read .containerignore with containers/storage's copy of the Docker pattern matcher, which was not recorded; pass dialects [\"dockerignore\"] for BuildKit's reading".to_string(),
        "tsconfig.json" | "jsconfig.json" => format!(
            "TypeScript matches the include and exclude globs of {base} with its own matcher, which is not modelled; pass dialects to compare the libraries that are"
        ),
        _ => format!(
            "cannot tell the dialect from the file name {file:?}; known names: .gitignore, .git/info/exclude, .dockerignore and <Dockerfile>.dockerignore, CODEOWNERS, .editorconfig, .github/workflows/*.yml; or give dialects"
        ),
    })
}

// ---------------------------------------------------------------------------
// pattern lists
// ---------------------------------------------------------------------------

/// One pattern as a dialect is given it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The pattern's number: its line in the file, or its position (from 1)
    /// in `patterns`.
    pub line: usize,
    /// What the engine reads (a CODEOWNERS line with an owner appended).
    pub text: String,
    /// What the result shows.
    pub shown: String,
}

/// The lines of a file: split at `\n`, a trailing `\r` removed, no empty
/// line after a final newline.
pub fn file_lines(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l).to_string()).collect();
    if text.ends_with('\n') {
        lines.pop();
    }
    lines
}

/// The text of a CODEOWNERS line before its first unescaped space or tab
/// (the pattern), and whether owners follow.
fn codeowners_pattern(line: &str) -> (&str, bool) {
    let l = line.trim_matches(|c: char| c == ' ' || c == '\t');
    let mut esc = false;
    for (j, ch) in l.char_indices() {
        if esc {
            esc = false;
        } else if ch == '\\' {
            esc = true;
        } else if ch == ' ' || ch == '\t' {
            return (&l[..j], !l[j..].trim().is_empty());
        }
    }
    (l, false)
}

/// An EditorConfig section header (ecfg's reading): the name between `[`
/// and the last `]`, without an unescaped `#` or `;`.
fn section_name(line: &str) -> Option<&str> {
    let line = line.strip_prefix('\u{feff}').unwrap_or(line);
    if line.trim().is_empty() || line.starts_with('#') || line.starts_with(';') {
        return None;
    }
    let t = line.trim_start();
    if !t.starts_with('[') {
        return None;
    }
    let close = t.rfind(']')?;
    if close == 0 {
        return None;
    }
    let header = &t[1..close];
    let bytes = header.as_bytes();
    for i in 0..bytes.len() {
        if (bytes[i] == b'#' || bytes[i] == b';') && (i == 0 || bytes[i - 1] != b'\\') {
            return None;
        }
    }
    Some(header)
}

/// The patterns of a file's lines, numbered by line: CODEOWNERS lines give
/// the text before the owners, an `.editorconfig` its section names, other
/// files their lines that are not blank or `#` comments.
pub fn file_patterns(kind: Option<Dialect>, lines: &[String]) -> Vec<Entry> {
    let mut out = Vec::new();
    for (k, raw) in lines.iter().enumerate() {
        let line = if k == 0 { raw.strip_prefix('\u{feff}').unwrap_or(raw) } else { raw.as_str() };
        let text = match kind {
            Some(Dialect::EditorConfig) => match section_name(line) {
                Some(name) => name.to_string(),
                None => continue,
            },
            Some(Dialect::Codeowners) => {
                let t = line.trim_matches(|c: char| c == ' ' || c == '\t');
                if t.is_empty() || t.starts_with('#') {
                    continue;
                }
                codeowners_pattern(t).0.to_string()
            }
            _ => {
                if line.trim().is_empty() || line.starts_with('#') {
                    continue;
                }
                line.to_string()
            }
        };
        out.push(Entry { line: k + 1, text: text.clone(), shown: text });
    }
    out
}

/// Where the patterns of a call come from.
#[derive(Clone, Debug)]
pub enum Source {
    /// The `patterns` argument.
    Given(Vec<String>),
    /// The lines of a file read from the project, and the dialect its name
    /// gives (if any).
    File { lines: Vec<String>, kind: Option<Dialect> },
}

/// The list a dialect is given.
pub fn entries_for(d: Dialect, source: &Source) -> Vec<Entry> {
    match source {
        Source::Given(patterns) => patterns
            .iter()
            .enumerate()
            .map(|(k, p)| {
                // A CODEOWNERS line needs an owner to own anything; a pattern
                // is given one so that "owned" means "matched".
                let text = if d == Dialect::Codeowners { format!("{p} @glob-match") } else { p.clone() };
                Entry { line: k + 1, text, shown: p.clone() }
            })
            .collect(),
        Source::File { lines, kind } if *kind == Some(d) && d != Dialect::EditorConfig => lines
            .iter()
            .enumerate()
            .map(|(k, l)| Entry { line: k + 1, text: l.clone(), shown: l.clone() })
            .collect(),
        Source::File { lines, kind } => file_patterns(*kind, lines),
    }
}


// ---------------------------------------------------------------------------
// cost guard
// ---------------------------------------------------------------------------

/// C(n, k) as a float, for cost estimates (saturates to infinity).
fn binom(n: usize, k: usize) -> f64 {
    if k > n {
        return 0.0;
    }
    let k = k.min(n - k);
    let mut c = 1.0f64;
    for i in 0..k {
        c = c * (n - i) as f64 / (i + 1) as f64;
    }
    c
}

/// The backtracking work of matching `pattern` against `path` in an engine
/// that tries every end of every `*` run: a run that can only end in a few
/// places (before `/` or at the end for a `*` that stays inside a component,
/// before each occurrence of the literal that follows it) branches that
/// many ways, and the ends of `k` branching runs are increasing positions
/// among the `m` candidates, `C(m + 1, k)` choices, each tried by a loop over
/// the path.
fn star_cost(pattern: &str, path: &str) -> f64 {
    let p: Vec<char> = pattern.chars().collect();
    let len = path.chars().count();
    let count = |c: char| path.chars().filter(|&x| x == c).count();
    let (mut k, mut m) = (0usize, 0usize);
    let mut i = 0;
    while i < p.len() {
        match p[i] {
            '\\' => i += 2,
            '*' => {
                let mut j = i;
                while j < p.len() && p[j] == '*' {
                    j += 1;
                }
                let globstar = j - i >= 2;
                let cand = match p.get(j) {
                    None => 1,
                    Some('/') if !globstar => 1,
                    Some('/') => count('/') + 1,
                    Some('\\') => p.get(j + 1).map_or(1, |&c| count(c)),
                    Some('?' | '[' | '{' | '!' | '+' | '@' | '(') => len,
                    Some(&c) => count(c),
                };
                if cand > 1 {
                    k += 1;
                    m = m.max(cand);
                }
                i = j;
            }
            _ => i += 1,
        }
    }
    if k == 0 { len as f64 } else { binom(m + 1, k).max(1.0) * (len + 1) as f64 }
}

/// The same for engines that backtrack over path components at each `**`
/// component.
fn globstar_cost(pattern: &str, path: &str) -> f64 {
    let g = pattern.split('/').filter(|c| *c == "**").count();
    binom(path.split('/').count() + g, g)
}

/// The engines of some dialects backtrack over the ways of splitting the
/// path among the pattern's wildcards: EditorConfig, Python's pathlib 3.13
/// and full_match and CODEOWNERS over the `*` runs and the characters of the
/// path, gitignore and Python's glob over the `**` components and the
/// components of the path. A pattern (or a list, summed) whose estimate is
/// above the dialect's bound is not run; the bounds keep one match under
/// about a quarter of a second here.
pub fn cost_guard(d: Dialect, patterns: &[&str], path: &str) -> Option<String> {
    let (bound, per_char) = match d {
        Dialect::EditorConfig => (3e8, true),
        Dialect::Pathlib313 | Dialect::FullMatch | Dialect::Codeowners => (3e9, true),
        Dialect::Gitignore | Dialect::PyGlob => (5e6, false),
        _ => return None,
    };
    let total: f64 = patterns.iter().map(|p| if per_char { star_cost(p, path) } else { globstar_cost(p, path) }).sum();
    if total <= bound {
        return None;
    }
    let what = if per_char {
        let k = patterns.iter().map(|p| p.split("*").count().saturating_sub(1)).max().unwrap_or(0);
        format!("a pattern with {k} `*` against a path of {} characters", path.chars().count())
    } else {
        let k = patterns.iter().map(|p| p.split('/').filter(|c| *c == "**").count()).max().unwrap_or(0);
        format!("a pattern with {k} `**` components against a path of {} components", path.split('/').count())
    };
    Some(format!(
        "not run: {what}; this dialect's matcher backtracks over the ways of splitting the path among the wildcards (about {total:.0e} steps), which takes too long here"
    ))
}

// ---------------------------------------------------------------------------
// verdicts
// ---------------------------------------------------------------------------

/// A dialect's answer for one path.
#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord, Hash)]
pub enum Answer {
    Yes,
    No,
    /// The tool itself refuses the pattern or the path (throws, returns an
    /// error, GitHub refuses the workflow).
    Rejected,
    /// The engine does not model this case and gives no answer.
    NotModelled,
}

impl Answer {
    pub fn name(self) -> &'static str {
        match self {
            Answer::Yes => "yes",
            Answer::No => "no",
            Answer::Rejected => "rejected",
            Answer::NotModelled => "not_modelled",
        }
    }
}

/// One dialect's verdict for one path.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Verdict {
    pub answer: Answer,
    /// The pattern that decided: its number and text.
    pub by: Option<(usize, String)>,
    /// The ancestor directory whose exclusion decided (gitignore,
    /// .dockerignore).
    pub excluded_parent: Option<String>,
    /// Why there is no yes/no answer, or a pattern of the list the tool
    /// refuses although another one answered.
    pub message: Option<String>,
}

fn failure(e: &PatternError) -> (Answer, String) {
    match e {
        PatternError::Rejected(m) => (Answer::Rejected, m.clone()),
        PatternError::Unsupported(m) => (Answer::NotModelled, m.clone()),
    }
}

/// The call ran past [`DEADLINE`].
#[derive(Debug)]
pub struct Late;

/// The verdict of dialect `d` for `path` over `entries`, with the
/// dialect's list rule. `deadline`: stop between matches once it passes.
pub fn verdict(d: Dialect, entries: &[Entry], path: &str, o: &Options, deadline: std::time::Instant) -> Result<Verdict, Late> {
    if std::time::Instant::now() > deadline {
        return Err(Late);
    }
    let not_run = |m: String| Verdict { answer: Answer::NotModelled, by: None, excluded_parent: None, message: Some(m) };
    match gd::row(d).list {
        ListRule::LastMatchWins => {
            if d == Dialect::Codeowners {
                if let Some(e) = entries.iter().find(|e| e.text != e.shown && codeowners_pattern(&e.shown).1) {
                    return Ok(not_run(format!(
                        "pattern {}: codeowners: give one pattern (escape a space in it as `\\ `; text after whitespace is an owner)",
                        e.line
                    )));
                }
            }
            let texts: Vec<&str> = entries.iter().map(|e| e.text.as_str()).collect();
            if let Some(m) = cost_guard(d, &texts, path) {
                return Ok(not_run(m));
            }
            Ok(match PatternList::new(d, &texts).decide(path, o) {
                Ok(dec) => Verdict {
                    answer: if dec.selected { Answer::Yes } else { Answer::No },
                    by: dec.by.map(|k| (entries[k].line, entries[k].shown.clone())),
                    excluded_parent: dec.via_parent.map(|len| format!("{}/", path.get(..len).unwrap_or(path))),
                    message: None,
                },
                Err(e) => {
                    let (answer, message) = failure(&e);
                    Verdict { answer, by: None, excluded_parent: None, message: Some(message) }
                }
            })
        }
        ListRule::AnyMatches => {
            let mut first_fail: Option<(usize, Answer, String)> = None;
            let mut hit: Option<usize> = None;
            for (k, e) in entries.iter().enumerate() {
                if std::time::Instant::now() > deadline {
                    return Err(Late);
                }
                let r = match cost_guard(d, &[e.text.as_str()], path) {
                    Some(m) => Err(PatternError::Unsupported(m)),
                    None => globdiff::matches(d, &e.text, path, o),
                };
                match r {
                    Ok(true) => {
                        hit = Some(k);
                        break;
                    }
                    Ok(false) => {}
                    Err(err) => {
                        if first_fail.is_none() {
                            let (a, m) = failure(&err);
                            first_fail = Some((k, a, m));
                        }
                    }
                }
            }
            let fail_note = |k: usize, m: &str| {
                let e = &entries[k];
                if entries.len() == 1 { m.to_string() } else { format!("pattern {} ({}): {m}", e.line, quote(&e.shown)) }
            };
            Ok(match (hit, first_fail) {
                (Some(k), fail) => Verdict {
                    answer: Answer::Yes,
                    by: Some((entries[k].line, entries[k].shown.clone())),
                    excluded_parent: None,
                    message: fail.map(|(j, a, m)| {
                        format!("{} (another pattern decided)", fail_note(j, &format!("{}: {m}", a.name().replace('_', " "))))
                    }),
                },
                (None, Some((j, a, m))) => Verdict { answer: a, by: None, excluded_parent: None, message: Some(fail_note(j, &m)) },
                (None, None) => Verdict { answer: Answer::No, by: None, excluded_parent: None, message: None },
            })
        }
    }
}

/// What "yes" means for a dialect.
pub fn yes_means(d: Dialect, filter: Option<Filter>) -> String {
    match d {
        Dialect::Gitignore => "ignored by git (the last matching line decides; a path inside an excluded directory stays excluded)".into(),
        Dialect::Dockerignore => "left out of the build context (the last matching line decides)".into(),
        Dialect::Codeowners => "owned: the last matching line has owners".into(),
        Dialect::EditorConfig => "a [section] applies to the file".into(),
        Dialect::GithubActions => match filter {
            Some(f) if f.ignore() => format!("ignored by {} (the last matching pattern decides; ! re-includes)", f.name()),
            Some(f) => format!("included by {} (the last matching pattern decides; ! excludes)", f.name()),
            None => "selected by the filter list (the last matching pattern decides; ! excludes)".into(),
        },
        Dialect::PyGlob => "listed by glob.glob for a tree where the path exists".into(),
        Dialect::Bash => "listed by the shell's pathname expansion for a tree where the path exists".into(),
        _ => "matched by at least one pattern".into(),
    }
}

/// The options a call sets that this dialect does not read.
fn ignored_options(d: Dialect, o: &Options) -> Vec<&'static str> {
    let read = gd::row(d).options;
    let set = [("dot", o.dot), ("nocase", o.nocase), ("match_base", o.match_base), ("posix", o.posix)];
    set.iter().filter(|(name, on)| *on && !read.contains(name)).map(|(name, _)| *name).collect()
}

// ---------------------------------------------------------------------------
// text helpers
// ---------------------------------------------------------------------------

fn visible(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{feff}') => {
                out.push_str(&format!("\\u{{{:x}}}", c as u32))
            }
            c => out.push(c),
        }
    }
    out
}

fn quote(text: &str) -> String {
    let shown: String = text.chars().take(MAX_QUOTE).collect();
    let shown = visible(&shown);
    if text.chars().count() > MAX_QUOTE { format!("`{shown}…`") } else { format!("`{shown}`") }
}

/// `a, b and c`, or `a, b, c and 3 more` beyond `max` names.
fn name_list<S: AsRef<str>>(names: &[S], max: usize) -> String {
    let shown: Vec<&str> = names.iter().take(max).map(|x| x.as_ref()).collect();
    if names.len() > max {
        return format!("{} and {} more", shown.join(", "), names.len() - max);
    }
    match shown.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        Some((last, _)) => last.to_string(),
        None => String::new(),
    }
}

// ---------------------------------------------------------------------------
// the tool
// ---------------------------------------------------------------------------

fn dialect_ids() -> String {
    let ids: Vec<String> = globdiff::TABLE.iter().map(|r| format!("\"{}\"", r.id)).collect();
    format!("[{}]", ids.join(","))
}

fn dialect_help() -> String {
    globdiff::TABLE.iter().map(|r| format!("{} = {}", r.id, r.name)).collect::<Vec<_>>().join("; ")
}

fn glob_match() -> Tool {
    let ids = dialect_ids();
    let filters = r#"["paths","paths-ignore","branches","branches-ignore","tags","tags-ignore"]"#;
    let input = format!(
        r#"{{"type":"object","properties":{{
"patterns":{{"type":"array","items":{{"type":"string","maxLength":{MAX_CHARS}}},"maxItems":{MAX_PATTERNS},"description":"The patterns in order, as written in the file or array (a .gitignore's lines, a paths: list, a picomatch array). Leave out to read the file named by file. For codeowners a bare pattern is given an owner, so yes means it matches."}},
"paths":{{"type":"array","items":{{"type":"string","maxLength":{MAX_CHARS}}},"minItems":1,"maxItems":{MAX_PATHS},"description":"Paths as the tool sees them, /-separated: relative to the pattern file's directory for .gitignore and .editorconfig, to the build context for .dockerignore, to the repository top for CODEOWNERS and GitHub paths filters; ref names (main, v1.2) for branches and tags filters. A trailing / marks a directory."}},
"dialects":{{"type":"array","items":{{"type":"string","enum":{ids}}},"minItems":1,"description":"Readers to ask: {help}. Default: the dialect of file when file is given, else all of them."}},
"file":{{"type":"string","minLength":1,"maxLength":{MAX_CHARS},"description":"A pattern file: .gitignore, .git/info/exclude, .dockerignore or Dockerfile.dockerignore, CODEOWNERS, .editorconfig (its [section] names), or a workflow under .github/workflows/ (give its filter's patterns and github_filter). Its name picks the dialect; without patterns the file is read from the project root."}},
"github_filter":{{"type":"string","enum":{filters},"description":"The workflow key the patterns are under (gha dialect): the result then says whether the workflow runs for a push that changed all the paths (paths, paths-ignore) or for each ref name (branches, tags and their -ignore forms)."}},
"options":{{"type":"object","properties":{{
"dot":{{"type":"boolean","description":"minimatch/picomatch dot, bash dotglob, Python glob include_hidden: wildcards match names that start with a dot."}},
"nocase":{{"type":"boolean","description":"minimatch/picomatch nocase, bash nocaseglob, git core.ignoreCase, pathlib case_sensitive=False."}},
"match_base":{{"type":"boolean","description":"minimatch/picomatch matchBase: a pattern without / is matched against the last path component."}},
"posix":{{"type":"boolean","description":"picomatch posix: true, as fast-glob and tinyglobby pass it: [!a] means not-a."}},
"dir":{{"type":"boolean","description":"Every path is a directory (a trailing / says the same for one path)."}}
}},"additionalProperties":false,"description":"Matching options; each dialect reads the ones its tool has (the result lists the ones it ignores)."}},
"root":{{"type":"string","description":"{ROOT_DESCRIPTION} Used only to read file."}}
}},"required":["paths"],"additionalProperties":false}}"#,
        help = dialect_help()
    );
    let output = r#"{"type":"object","properties":{
"dialects":{"type":"array","description":"The dialects asked, in display order.","items":{"type":"object","properties":{
"id":{"type":"string"},
"name":{"type":"string","description":"Library and version, or tool."},
"used_by":{"type":"string","description":"Where this dialect is what decides."},
"list_rule":{"type":"string","enum":["last_match_wins","any_matches"],"description":"last_match_wins: the last matching pattern decides and ! negates (gitignore, dockerignore, gha, codeowners); any_matches: each pattern stands alone and a path is selected when one matches."},
"yes_means":{"type":"string"},
"options_ignored":{"type":"array","items":{"type":"string"},"description":"Options the call set that this dialect's tool does not have."}
},"required":["id","name","used_by","list_rule","yes_means","options_ignored"],"additionalProperties":false}},
"source":{"type":"object","properties":{
"file":{"type":["string","null"]},
"file_dialect":{"type":["string","null"],"description":"The dialect the file name gives."},
"read_from_disk":{"type":"boolean"},
"patterns":{"type":"integer","description":"Patterns given, or lines of the file read."},
"relative_to":{"type":["string","null"],"description":"What the paths are relative to, from the file name."}
},"required":["file","file_dialect","read_from_disk","patterns","relative_to"],"additionalProperties":false},
"counts":{"type":"object","properties":{"paths":{"type":"integer"},"agree":{"type":"integer"},"differ":{"type":"integer"}},"required":["paths","agree","differ"],"additionalProperties":false},
"results":{"type":"array","description":"One entry per path, in the order given.","items":{"type":"object","properties":{
"path":{"type":"string"},
"agree":{"type":"boolean","description":"Every dialect asked gives the same answer."},
"answers":{"type":"array","description":"The dialects grouped by identical verdicts.","items":{"type":"object","properties":{
"dialects":{"type":"array","items":{"type":"string"}},
"answer":{"type":"string","enum":["yes","no","rejected","not_modelled"],"description":"yes: selected (see yes_means of the dialect); rejected: the tool itself refuses the pattern or path (it throws, returns an error, GitHub refuses the workflow); not_modelled: the engine does not model this case and gives no answer."},
"line":{"type":["integer","null"],"description":"The deciding pattern's line in the file, or its position in patterns (from 1); null when no pattern matched."},
"pattern":{"type":["string","null"]},
"excluded_parent":{"type":["string","null"],"description":"gitignore, dockerignore: the ancestor directory excluded by that line, which decides for everything inside it."},
"message":{"type":["string","null"]}
},"required":["dialects","answer","line","pattern","excluded_parent","message"],"additionalProperties":false}}
},"required":["path","agree","answers"],"additionalProperties":false}},
"splits":{"type":"array","description":"The paths that differ, grouped by how the dialects split on them.","items":{"type":"object","properties":{
"yes":{"type":"array","items":{"type":"string"}},
"no":{"type":"array","items":{"type":"string"}},
"rejected":{"type":"array","items":{"type":"string"}},
"not_modelled":{"type":"array","items":{"type":"string"}},
"paths":{"type":"array","items":{"type":"string"}},
"paths_total":{"type":"integer"}
},"required":["yes","no","rejected","not_modelled","paths","paths_total"],"additionalProperties":false}},
"github":{"type":["object","null"],"description":"With github_filter: whether the workflow runs.","properties":{
"filter":{"type":"string"},
"runs":{"type":"array","items":{"type":"object","properties":{
"changed":{"type":"array","items":{"type":"string"},"description":"The changed files of the push (paths filters), or one ref name."},
"runs":{"type":["boolean","null"]},
"error":{"type":["string","null"],"description":"GitHub refuses the workflow, or the case is not modelled."}
},"required":["changed","runs","error"],"additionalProperties":false}}
},"required":["filter","runs"],"additionalProperties":false},
"notes":{"type":"array","items":{"type":"string"}}
},"required":["dialects","source","counts","results","splits","github","notes"],"additionalProperties":false}"#;
    Tool::new(
        "glob_match",
        "Does this glob pattern list match these paths, per tool",
        "Says whether an ordered list of glob patterns selects each path in each tool that reads globs, ported from the tools' sources or recorded on GitHub and checked against the real programs: minimatch 9/10/11, picomatch 2/4 (micromatch, Jest, Vite, fast-glob), bash globstar, git (.gitignore), EditorConfig sections, Python fnmatch, PurePath.match (3.11, 3.12, 3.13+), full_match and glob.glob, Go path.Match and filepath.Match, BuildKit's .dockerignore, GitHub Actions paths/branches/tags filters and CODEOWNERS. Each tool's own list rule applies (the last matching line decides and ! negates in gitignore, .dockerignore, GitHub filters and CODEOWNERS; elsewhere any pattern matches), and the result names the deciding pattern, groups the paths on which the tools disagree, and for a GitHub filter says whether the workflow runs. Name a file (.dockerignore, .gitignore, CODEOWNERS, .editorconfig) and its name picks the reader; leave out patterns and the file is read from the project. Call it when writing or debugging globs instead of reasoning it out: **/*.js matches a.js in minimatch but not in Python's fnmatch or Go, a pattern with a slash is anchored in gitignore, ! cannot re-include a file inside an excluded directory, docs/* on GitHub CODEOWNERS owns no subdirectory, **/README.md matches xREADME.md in a GitHub paths filter, and picomatch reads [!a] as ! or a.",
        &input,
        run,
    )
    .output_schema(output)
    .read_only()
    .idempotent()
}

fn run(args: &Json) -> ToolResult {
    match glob_match_run(args) {
        Ok(r) => r,
        Err(e) => ToolResult::error(e),
    }
}

fn options_of(args: &Json) -> Options {
    let o = get(args, "options");
    let flag = |k: &str| o.and_then(|o| get_bool(o, k)).unwrap_or(false);
    Options { dot: flag("dot"), nocase: flag("nocase"), match_base: flag("match_base"), posix: flag("posix"), is_dir: flag("dir") }
}

/// The groups of identical verdicts for one path, in the order of the
/// first dialect of each.
fn grouped(verdicts: &[(Dialect, Verdict)]) -> Vec<(Vec<Dialect>, Verdict)> {
    let mut groups: Vec<(Vec<Dialect>, Verdict)> = Vec::new();
    for (d, v) in verdicts {
        match groups.iter_mut().find(|(_, g)| g == v) {
            Some((ds, _)) => ds.push(*d),
            None => groups.push((vec![*d], v.clone())),
        }
    }
    groups
}

/// The split of the dialects on one path: the ids per answer.
type Split = [Vec<&'static str>; 4];

fn split_of(verdicts: &[(Dialect, Verdict)]) -> Split {
    let mut sp: Split = Default::default();
    for (d, v) in verdicts {
        let k = match v.answer {
            Answer::Yes => 0,
            Answer::No => 1,
            Answer::Rejected => 2,
            Answer::NotModelled => 3,
        };
        sp[k].push(d.id());
    }
    sp
}

fn split_sentence(sp: &Split) -> String {
    let mut parts = Vec::new();
    for (k, word) in ["yes in", "no in", "rejected by", "not modelled in"].iter().enumerate() {
        if !sp[k].is_empty() {
            let n = sp[k].len();
            let names = name_list(&sp[k], MAX_NAMED_DIALECTS);
            parts.push(if n > MAX_NAMED_DIALECTS || n > 2 { format!("{word} {n} ({names})") } else { format!("{word} {names}") });
        }
    }
    parts.join(", ")
}

fn by_text(v: &Verdict) -> String {
    let mut t = match &v.by {
        Some((line, p)) => format!("line {line} {}", quote(p)),
        None => "no pattern matches".to_string(),
    };
    if let Some(dir) = &v.excluded_parent {
        t.push_str(&format!(", inside {}", quote(dir)));
    }
    t
}

fn glob_match_run(args: &Json) -> Result<ToolResult, String> {
    let paths: Vec<String> = get_strings(args, "paths").into_iter().map(String::from).collect();
    let given: Option<Vec<String>> = get(args, "patterns").map(|_| get_strings(args, "patterns").into_iter().map(String::from).collect());
    let file = get_str(args, "file");
    let filter = match get_str(args, "github_filter") {
        Some(name) => Some(Filter::from_name(name).ok_or_else(|| format!("unknown github_filter {name:?}"))?),
        None => None,
    };
    let opts = options_of(args);
    let named: Vec<Dialect> = get_strings(args, "dialects")
        .into_iter()
        .map(|id| Dialect::from_id(id).ok_or_else(|| format!("unknown dialect {id:?}")))
        .collect::<Result<_, _>>()?;

    // the file's dialect, and the dialects to ask
    let kind: Option<Result<FileKind, String>> = file.map(file_kind);
    let chosen: Vec<Dialect> = if !named.is_empty() {
        Dialect::all().filter(|d| named.contains(d)).collect()
    } else if let Some(k) = &kind {
        match k {
            Ok(k) => vec![k.dialect],
            Err(e) => return Err(e.clone()),
        }
    } else if filter.is_some() {
        vec![Dialect::GithubActions]
    } else {
        Dialect::all().collect()
    };
    if filter.is_some() && !chosen.contains(&Dialect::GithubActions) {
        return Err("github_filter needs the gha dialect among the dialects".into());
    }
    let file_dialect = kind.as_ref().and_then(|k| k.as_ref().ok()).map(|k| k.dialect);
    if let (Some(f), Some(fd)) = (filter, file_dialect) {
        if fd != Dialect::GithubActions {
            return Err(format!("github_filter {} is for a workflow file, not {}", f.name(), file.unwrap_or_default()));
        }
    }

    // the patterns
    let mut notes: Vec<String> = Vec::new();
    let (source, read_from_disk) = match (given, file) {
        (Some(p), _) => (Source::Given(p), false),
        (None, None) => return Err("give patterns, or a file to read them from".into()),
        (None, Some(f)) => {
            if let Some(Ok(k)) = &kind {
                if !k.readable {
                    return Err(format!(
                        "{f} is a workflow: this tool does not read YAML; give the filter's patterns in patterns and its key in github_filter"
                    ));
                }
            }
            let root = Root::from_args(args)?;
            let rel = root.resolve(f)?;
            let bytes = read_file(&root.abs(&rel), true)
                .map_err(|e| format!("{f}: {e}"))?
                .ok_or_else(|| format!("{f}: no such file under the root {}", root.dir.display()))?;
            let text = String::from_utf8(bytes).map_err(|_| format!("{f}: not valid UTF-8"))?;
            let lines = file_lines(&text);
            if lines.len() > MAX_PATTERNS {
                return Err(format!("{f} has {} lines; at most {MAX_PATTERNS} are read", lines.len()));
            }
            if lines.iter().any(|l| l.chars().count() > MAX_CHARS) {
                return Err(format!("{f} has a line longer than {MAX_CHARS} characters"));
            }
            (Source::File { lines, kind: file_dialect }, true)
        }
    };
    let pattern_count = match &source {
        Source::Given(p) => p.len(),
        Source::File { lines, .. } => lines.len(),
    };
    let lists: Vec<(Dialect, Vec<Entry>)> = chosen.iter().map(|&d| (d, entries_for(d, &source))).collect();
    for (d, entries) in &lists {
        let pairs = entries.len().max(1) * paths.len();
        if pairs > MAX_PAIRS {
            return Err(format!(
                "{} patterns × {} paths is {pairs} pairs for {}; at most {MAX_PAIRS} per call: split the paths",
                entries.len(),
                paths.len(),
                d.id()
            ));
        }
    }

    // notes
    if let Source::File { kind, .. } = &source {
        let others: Vec<&str> = chosen.iter().filter(|d| Some(**d) != *kind || **d == Dialect::EditorConfig).map(|d| d.id()).collect();
        let what = match kind {
            Some(Dialect::Codeowners) => "the pattern of each line (before the owners)",
            Some(Dialect::EditorConfig) => "the [section] names",
            _ => "the lines that are not blank or # comments",
        };
        if !others.is_empty() {
            notes.push(format!("{} {} {what} of the file, numbered by line.", name_list(&others, 8), if others.len() == 1 { "reads" } else { "read" }));
        }
        if lists.iter().all(|(_, e)| e.is_empty()) {
            notes.push("The file has no patterns.".into());
        }
    }
    if matches!(source, Source::Given(_)) && chosen.contains(&Dialect::Codeowners) {
        notes.push("codeowners: each pattern was given an owner, so yes means it matches; to see lines without owners unown a path, read the CODEOWNERS file (file without patterns).".into());
    }
    let string_matchers: Vec<&str> = chosen
        .iter()
        .filter(|d| !matches!(d, Dialect::Bash | Dialect::Gitignore | Dialect::PyGlob | Dialect::Dockerignore))
        .map(|d| d.id())
        .collect();
    if paths.iter().any(|p| p.ends_with('/') && p.len() > 1) && !string_matchers.is_empty() {
        notes.push(format!(
            "A trailing / marks a directory for bash, gitignore, pyglob and dockerignore; {} match the text with the slash, as they would if handed it.",
            name_list(&string_matchers, 8)
        ));
    }
    let any_rule: Vec<&str> = lists
        .iter()
        .filter(|(d, e)| gd::row(*d).list == ListRule::AnyMatches && e.iter().any(|e| e.text.starts_with('!')))
        .map(|(d, _)| d.id())
        .collect();
    if !any_rule.is_empty() {
        notes.push(format!(
            "{} take each pattern on its own (any match selects): a ! pattern there does not re-include or exclude, it is one more pattern (in minimatch and picomatch it matches every path the rest of it does not).",
            name_list(&any_rule, 8)
        ));
    }
    if let Some(f) = filter {
        if !f.per_push() {
            notes.push(format!("{}: each path is a ref name (main, v1.2, without refs/heads/ or refs/tags/).", f.name()));
        }
    }

    // verdicts
    let mut results = Vec::new();
    let mut splits: Vec<(Split, Vec<String>)> = Vec::new();
    let mut per_path: Vec<(String, Vec<(Dialect, Verdict)>)> = Vec::new();
    let (mut agree, mut differ) = (0usize, 0usize);
    let deadline = std::time::Instant::now() + DEADLINE;
    let mut seen: std::collections::HashMap<&str, Vec<(Dialect, Verdict)>> = std::collections::HashMap::new();
    for (done, path) in paths.iter().enumerate() {
        let mut verdicts: Vec<(Dialect, Verdict)> = Vec::with_capacity(lists.len());
        if let Some(v) = seen.get(path.as_str()) {
            verdicts = v.clone();
        }
        for (d, entries) in lists.iter().skip(verdicts.len()) {
            match verdict(*d, entries, path, &opts, deadline) {
                Ok(v) => verdicts.push((*d, v)),
                Err(Late) => {
                    return Err(format!(
                        "stopped after {} s with {} of {} paths answered (at {} for {}): ask about fewer paths or patterns at a time",
                        DEADLINE.as_secs(),
                        done,
                        paths.len(),
                        d.id(),
                        quote(path)
                    ));
                }
            }
        }
        seen.entry(path.as_str()).or_insert_with(|| verdicts.clone());
        let same = verdicts.windows(2).all(|w| w[0].1.answer == w[1].1.answer);
        if same {
            agree += 1;
        } else {
            differ += 1;
            let sp = split_of(&verdicts);
            match splits.iter_mut().find(|(s, _)| *s == sp) {
                Some((_, ps)) => ps.push(path.clone()),
                None => splits.push((sp, vec![path.clone()])),
            }
        }
        let answers: Vec<Json> = grouped(&verdicts)
            .into_iter()
            .map(|(ds, v)| {
                obj(vec![
                    ("dialects", arr(ds.iter().map(|d| s(d.id())).collect())),
                    ("answer", s(v.answer.name())),
                    ("line", v.by.as_ref().map_or(null(), |(l, _)| n(*l))),
                    ("pattern", opt_s(v.by.as_ref().map(|(_, p)| p.clone()))),
                    ("excluded_parent", opt_s(v.excluded_parent.clone())),
                    ("message", opt_s(v.message.clone())),
                ])
            })
            .collect();
        results.push(obj(vec![("path", s(path.as_str())), ("agree", b(same)), ("answers", arr(answers))]));
        per_path.push((path.clone(), verdicts));
    }

    // GitHub: does the workflow run?
    let mut github = null();
    let mut github_sentence = String::new();
    if let Some(f) = filter {
        let entries = &lists.iter().find(|(d, _)| *d == Dialect::GithubActions).expect("gha is chosen").1;
        let patterns: Vec<String> = entries.iter().map(|e| e.text.clone()).collect();
        let groups: Vec<Vec<&str>> =
            if f.per_push() { vec![paths.iter().map(String::as_str).collect()] } else { paths.iter().map(|p| vec![p.as_str()]).collect() };
        let mut runs = Vec::new();
        let (mut yes, mut no, mut failed) = (Vec::new(), Vec::new(), 0usize);
        for g in &groups {
            let r = globdiff::dialect::gha::triggers(&patterns, f.ignore(), g);
            let (value, error) = match &r {
                Ok(v) => (b(*v), null()),
                Err(e) => (null(), s(e.to_string())),
            };
            match r {
                Ok(true) => yes.push(g.join(" ")),
                Ok(false) => no.push(g.join(" ")),
                Err(_) => failed += 1,
            }
            runs.push(obj(vec![("changed", arr(g.iter().map(|p| s(*p)).collect())), ("runs", value), ("error", error)]));
        }
        github_sentence = if f.per_push() {
            match (yes.len(), no.len()) {
                (1, _) => format!(" GitHub Actions {}: the workflow runs for this push.", f.name()),
                (_, 1) => format!(" GitHub Actions {}: the workflow does not run for this push.", f.name()),
                _ => format!(" GitHub Actions {}: GitHub refuses the workflow.", f.name()),
            }
        } else {
            let mut t = format!(" GitHub Actions {}:", f.name());
            if !yes.is_empty() {
                let q: Vec<String> = yes.iter().map(|r| quote(r)).collect();
                let q: Vec<&str> = q.iter().map(String::as_str).collect();
                t.push_str(&format!(" runs for {}", name_list(&q, MAX_NAMED)));
            }
            if !no.is_empty() {
                let q: Vec<String> = no.iter().map(|r| quote(r)).collect();
                let q: Vec<&str> = q.iter().map(String::as_str).collect();
                t.push_str(&format!("{} not for {}", if yes.is_empty() { "" } else { ";" }, name_list(&q, MAX_NAMED)));
            }
            if failed > 0 {
                t.push_str(&format!("{} GitHub refuses the workflow", if yes.is_empty() && no.is_empty() { "" } else { ";" }));
            }
            t.push('.');
            t
        };
        github = obj(vec![("filter", s(f.name())), ("runs", arr(runs))]);
    }

    // summary
    let mut summary = if chosen.len() == 1 {
        single_summary(chosen[0], filter, &per_path)
    } else {
        multi_summary(chosen.len(), &per_path, &splits, agree, differ)
    };
    summary.push_str(&github_sentence);

    let dialects: Vec<Json> = chosen
        .iter()
        .map(|&d| {
            let row = gd::row(d);
            obj(vec![
                ("id", s(row.id)),
                ("name", s(row.name)),
                ("used_by", s(row.used_by)),
                ("list_rule", s(if row.list == ListRule::LastMatchWins { "last_match_wins" } else { "any_matches" })),
                ("yes_means", s(yes_means(d, filter))),
                ("options_ignored", arr(ignored_options(d, &opts).into_iter().map(s).collect())),
            ])
        })
        .collect();
    let relative_to = kind.as_ref().and_then(|k| k.as_ref().ok()).map(|k| k.relative_to.clone());
    let source_json = obj(vec![
        ("file", opt_s(file)),
        ("file_dialect", opt_s(file_dialect.map(|d| d.id()))),
        ("read_from_disk", b(read_from_disk)),
        ("patterns", n(pattern_count)),
        ("relative_to", opt_s(relative_to)),
    ]);
    let splits_json: Vec<Json> = splits
        .iter()
        .map(|(sp, ps)| {
            let ids = |k: usize| arr(sp[k].iter().map(|x| s(*x)).collect());
            obj(vec![
                ("yes", ids(0)),
                ("no", ids(1)),
                ("rejected", ids(2)),
                ("not_modelled", ids(3)),
                ("paths", arr(ps.iter().take(MAX_SPLIT_PATHS).map(|p| s(p.as_str())).collect())),
                ("paths_total", n(ps.len())),
            ])
        })
        .collect();
    let structured = obj(vec![
        ("dialects", arr(dialects)),
        ("source", source_json),
        ("counts", obj(vec![("paths", n(paths.len())), ("agree", n(agree)), ("differ", n(differ))])),
        ("results", arr(results)),
        ("splits", arr(splits_json)),
        ("github", github),
        ("notes", arr(notes.into_iter().map(s).collect())),
    ]);
    Ok(ToolResult::ok(summary, structured))
}

/// One dialect: which paths it selects, and the line that decided.
fn single_summary(d: Dialect, filter: Option<Filter>, per_path: &[(String, Vec<(Dialect, Verdict)>)]) -> String {
    let total = per_path.len();
    let mut by_answer: [Vec<String>; 4] = Default::default();
    for (path, vs) in per_path {
        let v = &vs[0].1;
        let k = match v.answer {
            Answer::Yes => 0,
            Answer::No => 1,
            Answer::Rejected => 2,
            Answer::NotModelled => 3,
        };
        let detail = match v.answer {
            Answer::Yes | Answer::No => by_text(v),
            _ => v.message.clone().unwrap_or_default(),
        };
        by_answer[k].push(format!("{} ({detail})", quote(path)));
    }
    let word = match (d, filter) {
        (Dialect::Gitignore, _) => "ignored",
        (Dialect::Dockerignore, _) => "left out of the build context",
        (Dialect::Codeowners, _) => "owned",
        (Dialect::EditorConfig, _) => "matched by a section",
        (Dialect::GithubActions, Some(f)) if f.ignore() => "ignored by the filter",
        (Dialect::GithubActions, _) => "included by the filter",
        _ => "matched",
    };
    if total == 1 {
        let (path, vs) = &per_path[0];
        let v = &vs[0].1;
        return match v.answer {
            Answer::Yes => format!("{}: {} is {word} ({}).", d.name(), quote(path), by_text(v)),
            Answer::No => format!("{}: {} is not {word} ({}).", d.name(), quote(path), by_text(v)),
            Answer::Rejected => format!("{}: the tool refuses it: {}.", d.name(), v.message.clone().unwrap_or_default()),
            Answer::NotModelled => format!("{}: no answer for {}: {}.", d.name(), quote(path), v.message.clone().unwrap_or_default()),
        };
    }
    let mut t = if by_answer[0].is_empty() {
        format!("{}: none of {} {word}", d.name(), plural(total, "path", "paths"))
    } else {
        format!("{}: {} of {} {word}", d.name(), by_answer[0].len(), plural(total, "path", "paths"))
    };
    let list = |items: &[String]| -> String { name_list(items, MAX_NAMED) };
    if !by_answer[0].is_empty() {
        t.push_str(&format!(": {}", list(&by_answer[0])));
    }
    if !by_answer[1].is_empty() {
        t.push_str(&format!("; not {word}: {}", list(&by_answer[1])));
    }
    if !by_answer[2].is_empty() {
        t.push_str(&format!("; rejected by the tool: {}", list(&by_answer[2])));
    }
    if !by_answer[3].is_empty() {
        t.push_str(&format!("; not modelled: {}", list(&by_answer[3])));
    }
    t.push('.');
    t
}

/// Several dialects: how many paths they agree on, and how they split on
/// the others.
fn multi_summary(
    dialects: usize,
    per_path: &[(String, Vec<(Dialect, Verdict)>)],
    splits: &[(Split, Vec<String>)],
    agree: usize,
    differ: usize,
) -> String {
    let total = per_path.len();
    let head = format!("{} × {} dialects: ", plural(total, "path", "paths"), dialects);
    if differ == 0 {
        let answers: Vec<&str> = {
            let mut a: Vec<&str> = per_path.iter().map(|(_, vs)| vs[0].1.answer.name()).collect();
            a.sort();
            a.dedup();
            a
        };
        let what = if answers.len() == 1 { format!("the same answer ({})", answers[0].replace('_', " ")) } else { "the same answer".to_string() };
        return format!("{head}every dialect gives {what} for every path.");
    }
    let mut t = head;
    if agree > 0 {
        t.push_str(&format!(
            "{} {} the same answer from every dialect, {differ} {} not: ",
            agree,
            if agree == 1 { "path gets" } else { "paths get" },
            if differ == 1 { "does" } else { "do" }
        ));
    } else {
        t.push_str(if differ == 1 { "the dialects disagree: " } else { "the dialects disagree on every path: " });
    }
    let mut parts = Vec::new();
    for (sp, ps) in splits.iter().take(MAX_NAMED) {
        let q: Vec<String> = ps.iter().map(|p| quote(p)).collect();
        let q: Vec<&str> = q.iter().map(String::as_str).collect();
        parts.push(format!("{} {}", name_list(&q, 3), split_sentence(sp)));
    }
    t.push_str(&parts.join("; "));
    if splits.len() > MAX_NAMED {
        t.push_str(&format!("; and {} more splits", splits.len() - MAX_NAMED));
    }
    t.push('.');
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_pick_dialects() {
        assert_eq!(file_kind(".gitignore").unwrap().dialect, Dialect::Gitignore);
        assert_eq!(file_kind("src/.gitignore").unwrap().relative_to, "src/ (the directory that holds the .gitignore)");
        assert_eq!(file_kind(".git/info/exclude").unwrap().dialect, Dialect::Gitignore);
        assert_eq!(file_kind("web/.dockerignore").unwrap().dialect, Dialect::Dockerignore);
        assert_eq!(file_kind("Dockerfile.dockerignore").unwrap().dialect, Dialect::Dockerignore);
        assert_eq!(file_kind(".github/CODEOWNERS").unwrap().dialect, Dialect::Codeowners);
        assert_eq!(file_kind("docs/CODEOWNERS").unwrap().relative_to, "the top of the repository");
        assert_eq!(file_kind(".editorconfig").unwrap().dialect, Dialect::EditorConfig);
        let w = file_kind(".github/workflows/ci.yml").unwrap();
        assert_eq!((w.dialect, w.readable), (Dialect::GithubActions, false));
        assert!(file_kind(".prettierignore").unwrap_err().contains("node-ignore"));
        assert!(file_kind(".npmignore").unwrap_err().contains("npm-packlist"));
        assert!(file_kind("notes.txt").unwrap_err().contains("known names"));
    }

    #[test]
    fn file_patterns_keep_line_numbers() {
        let lines = file_lines("# c\n\n*.log\n!keep.log\r\n");
        assert_eq!(lines, vec!["# c", "", "*.log", "!keep.log"]);
        let e = file_patterns(Some(Dialect::Gitignore), &lines);
        assert_eq!(e.iter().map(|e| (e.line, e.text.as_str())).collect::<Vec<_>>(), vec![(3, "*.log"), (4, "!keep.log")]);
        let co = file_lines("# owners\n*.js @web\ndocs/\\ x/ @docs @x\n/build/\n");
        let e = file_patterns(Some(Dialect::Codeowners), &co);
        assert_eq!(e.iter().map(|e| (e.line, e.text.as_str())).collect::<Vec<_>>(), vec![(2, "*.js"), (3, "docs/\\ x/"), (4, "/build/")]);
        let ec = file_lines("root = true\n[*]\nindent_size = 2\n[{Makefile,*.mk}]\n; c\n[a#b]\n");
        let e = file_patterns(Some(Dialect::EditorConfig), &ec);
        assert_eq!(e.iter().map(|e| (e.line, e.text.as_str())).collect::<Vec<_>>(), vec![(2, "*"), (4, "{Makefile,*.mk}")]);
    }
}
