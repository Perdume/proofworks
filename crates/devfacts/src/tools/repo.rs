//! Repository rules: what git's ignore rules, GitHub's CODEOWNERS and
//! EditorConfig decide for paths of the project.
//!
//! - `gitignore_check`: git's verdict for each path, the rule that decided,
//!   whether git tracks it (then no ignore rule applies), rules that match
//!   but git never applies, and a fix.
//! - `gitignore_whatif`: the files whose verdict a proposed `.gitignore`
//!   edit changes, without touching the disk.
//! - `codeowners_lookup`: GitHub's owners of each path, the deciding line,
//!   earlier lines it overrides, and where gitignore-style tools disagree.
//! - `editorconfig_resolve`: the effective EditorConfig properties of each
//!   path, and the file and section that set each one.
//!
//! Engines: `ignorespec` (checked against `git check-ignore` on recorded and
//! fresh cases), `codeowners` (GitHub's matcher as ported by hmarr/codeowners,
//! and the gitignore reading), `ecfg` (the EditorConfig Python core).

use crate::root::{read_file, RelPath, Root, ROOT_DESCRIPTION};
use crate::val::{arr, b, get_array, get_bool, get_str, get_strings, get_usize, n, null, obj, opt_s, plural, s};
use ignorespec::fs::Repo;
use ignorespec::index::Index;
use ignorespec::{Dialect, Ignore, Match};
use mcpserve::{Json, Tool, ToolResult};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// The tools of this group, in the order clients list them.
pub fn tools() -> Vec<Tool> {
    vec![gitignore_check(), gitignore_whatif(), codeowners_lookup(), editorconfig_resolve()]
}

/// Most paths in one call.
const MAX_PATHS: usize = 1000;
/// Most directory entries `gitignore_whatif` looks at before it stops.
pub const MAX_WALK_ENTRIES: usize = 200_000;
/// GitHub does not load a CODEOWNERS file of 3 MB or more.
const CODEOWNERS_MAX_BYTES: usize = 3 * 1024 * 1024;

fn schema_paths(what: &str) -> String {
    format!(
        r#"{{"type":"array","items":{{"type":"string","minLength":1}},"minItems":1,"maxItems":{MAX_PATHS},"description":"{what}"}}"#
    )
}

fn tool_error(message: impl Into<String>) -> ToolResult {
    ToolResult::error(message)
}

// ---------------------------------------------------------------------------
// git: opening the repository around the root
// ---------------------------------------------------------------------------

/// The working tree a gitignore tool looks at.
struct GitTree {
    root: Root,
    repo: Repo,
    index: Option<Index>,
    /// Inside a git repository (else only `.gitignore` files count, as tools
    /// that honor them outside git do).
    is_git: bool,
    /// The root relative to the top of the working tree ("" when equal).
    prefix: String,
}

const GIT_VERSION_DESCRIPTION: &str = "The git version to answer for, e.g. \"2.43.0\" or the output of `git --version`. git 2.52 changed how a `**` glued to a literal prefix (`foo**/bar`) matches; default: 2.52 and later.";
const IGNORE_CASE_DESCRIPTION: &str = "Override core.ignoreCase (default: the repository's git config, else false).";

/// `(major, minor)` of a git version string such as `git version 2.43.0`.
fn parse_git_version(text: &str) -> Option<(u32, u32)> {
    let t = text.trim();
    let t = t.strip_prefix("git version ").unwrap_or(t);
    let mut it = t.split('.');
    let major = it.next()?.trim().parse().ok()?;
    let minor = it.next()?.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().ok()?;
    Some((major, minor))
}

impl GitTree {
    fn open(args: &Json) -> Result<GitTree, String> {
        let root = Root::from_args(args)?;
        let (mut repo, is_git) = match Repo::discover(&root.dir) {
            Ok(r) => (r, true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                (Repo::plain(&root.dir).map_err(|e| format!("cannot read {}: {e}", root.dir.display()))?, false)
            }
            Err(e) => return Err(format!("cannot open the git repository at {}: {e}", root.dir.display())),
        };
        if let Some(v) = get_str(args, "git_version") {
            let Some(ver) = parse_git_version(v) else {
                return Err(format!("git_version {v:?}: expected a version such as \"2.43.0\""));
            };
            if ver < (2, 52) {
                repo.base.set_dialect(Dialect::Before2_52);
            }
        }
        if let Some(ic) = get_bool(args, "ignore_case") {
            repo.base.set_ignore_case(ic);
        }
        let index = match &repo.git_dir {
            Some(gd) => Index::load(&gd.join("index"), repo.config.sha256)
                .map_err(|e| format!("cannot read the git index {}: {e}", gd.join("index").display()))?,
            None => None,
        };
        let prefix = match root.dir.strip_prefix(&repo.top) {
            Ok(p) => p.to_string_lossy().replace('\\', "/"),
            Err(_) => String::new(),
        };
        Ok(GitTree { root, repo, index, is_git, prefix })
    }

    /// A root-relative path as a path relative to the top of the working tree.
    fn top_rel(&self, rel: &str) -> String {
        match (self.prefix.is_empty(), rel.is_empty()) {
            (true, _) => rel.to_string(),
            (false, true) => self.prefix.clone(),
            (false, false) => format!("{}/{rel}", self.prefix),
        }
    }

    /// The top-relative path back as a root-relative one.
    fn root_rel(&self, top_rel: &str) -> String {
        if self.prefix.is_empty() {
            return top_rel.to_string();
        }
        top_rel
            .strip_prefix(&self.prefix)
            .and_then(|r| r.strip_prefix('/'))
            .unwrap_or(top_rel)
            .to_string()
    }

    fn ignore_case(&self) -> bool {
        self.repo.base.ignore_case()
    }

    fn tracked(&self, top_rel: &str, is_dir: bool) -> bool {
        self.index.as_ref().is_some_and(|i| i.tracked(top_rel.as_bytes(), is_dir, self.ignore_case()))
    }

    fn info(&self) -> Json {
        obj(vec![
            ("root", s(self.root.dir.to_string_lossy())),
            ("top", s(self.repo.top.to_string_lossy())),
            ("git", b(self.is_git)),
            ("index", b(self.index.is_some())),
            ("ignore_case", b(self.ignore_case())),
            (
                "rules_of",
                s(match self.repo.base.mode().dialect {
                    Dialect::Current => "git 2.52 and later",
                    Dialect::Before2_52 => "git before 2.52",
                }),
            ),
        ])
    }
}

const REPOSITORY_SCHEMA: &str = r#"{"type":"object","description":"The working tree: the root, the top of the git working tree (rule sources are relative to it), whether it is a git repository with an index, the case mode and the git release whose rules apply.","properties":{"root":{"type":"string"},"top":{"type":"string"},"git":{"type":"boolean"},"index":{"type":"boolean"},"ignore_case":{"type":"boolean"},"rules_of":{"type":"string"}},"required":["root","top","git","index","ignore_case","rules_of"],"additionalProperties":false}"#;

const RULE_SCHEMA: &str = r#"{"type":"object","properties":{"source":{"type":"string"},"line":{"type":"integer"},"pattern":{"type":"string"},"negative":{"type":"boolean"}},"required":["source","line","pattern","negative"],"additionalProperties":false}"#;

fn lossy(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// A matching rule as `{source, line, pattern, negative}`.
fn rule_json(m: &Match<'_>) -> Json {
    obj(vec![
        ("source", s(m.source())),
        ("line", n(m.line() as usize)),
        ("pattern", s(lossy(&m.pattern().display()))),
        ("negative", b(m.pattern().negative())),
    ])
}

/// `.gitignore:3: *.o` style reference to a rule.
fn rule_ref(m: &Match<'_>) -> String {
    format!("{}:{} `{}`", m.source(), m.line(), lossy(&m.pattern().display()))
}

/// The change that makes a directory pattern exclude the directory's
/// contents instead of the directory, so a later `!` can re-include a file.
fn contents_pattern(m: &Match<'_>) -> (String, String) {
    let p = lossy(&m.pattern().display());
    let fix = if m.pattern().dir_only() { format!("{p}*") } else { format!("{p}/*") };
    (p, fix)
}

fn shell_quote(p: &str) -> String {
    if !p.is_empty() && p.bytes().all(|c| c.is_ascii_alphanumeric() || b"/._-+@%=:,".contains(&c)) {
        p.to_string()
    } else {
        format!("'{}'", p.replace('\'', r"'\''"))
    }
}

// ---------------------------------------------------------------------------
// gitignore_check
// ---------------------------------------------------------------------------

fn gitignore_check() -> Tool {
    let input = format!(
        r#"{{"type":"object","properties":{{"root":{{"type":"string","description":"{ROOT_DESCRIPTION}"}},"paths":{},"ignore_case":{{"type":"boolean","description":"{IGNORE_CASE_DESCRIPTION}"}},"git_version":{{"type":"string","description":"{}"}}}},"required":["paths"],"additionalProperties":false}}"#,
        schema_paths("Paths relative to the root. A trailing / marks a directory; paths need not exist."),
        GIT_VERSION_DESCRIPTION.replace('"', "\\\"")
    );
    let output = format!(
        r#"{{"type":"object","properties":{{"repository":{REPOSITORY_SCHEMA},"results":{{"type":"array","items":{{"type":"object","properties":{{
"path":{{"type":"string","description":"The path, relative to the root."}},
"is_dir":{{"type":"boolean"}},
"exists":{{"type":"boolean"}},
"tracked":{{"type":"boolean","description":"git tracks it (it is in the index): no ignore rule applies to it."}},
"ignored":{{"type":"boolean","description":"git treats it as ignored: a rule ignores it and it is not tracked."}},
"rule_ignores":{{"type":"boolean","description":"The ignore rules alone ignore it (true for a tracked path that would be ignored once untracked)."}},
"decided_by":{{"anyOf":[{RULE_SCHEMA},{{"type":"null"}}],"description":"The rule git check-ignore -v reports: the last matching one, which may be a negation."}},
"excluded_dir":{{"type":["string","null"],"description":"The ancestor directory whose exclusion decides the path: git never looks inside it."}},
"overridden":{{"type":"array","items":{RULE_SCHEMA},"description":"Other rules matching at the deciding level that lose to decided_by."}},
"unreachable":{{"type":"array","items":{RULE_SCHEMA},"description":"Rules that match the path but git never applies, because an ancestor directory is excluded."}},
"explanation":{{"type":"string"}},
"fix":{{"type":["string","null"],"description":"What to do when the verdict is probably not what was intended."}}
}},"required":["path","is_dir","exists","tracked","ignored","rule_ignores","decided_by","excluded_dir","overridden","unreachable","explanation","fix"],"additionalProperties":false}}}}}},"required":["repository","results"],"additionalProperties":false}}"#
    );
    Tool::new(
        "gitignore_check",
        "Is this path ignored by git, and why",
        "Gives git's own verdict for each path (the same as `git check-ignore -v` plus the index): ignored or not, the .gitignore / .git/info/exclude / core.excludesFile line that decided, whether git tracks the path (then .gitignore has no effect on it), rules that match but git never applies because a parent directory is excluded (`build/` + `!build/keep.txt`), and a fix. Use it instead of reasoning about gitignore patterns whenever you need to know whether git ignores, commits or shows a path, why a file keeps appearing in `git status`, or why a negation does not work.",
        &input,
        check_handler,
    )
    .output_schema(&output)
    .read_only()
    .idempotent()
}

fn check_handler(args: &Json) -> ToolResult {
    let tree = match GitTree::open(args) {
        Ok(t) => t,
        Err(e) => return tool_error(e),
    };
    let mut results = Vec::new();
    let (mut n_ignored, mut n_tracked, mut n_not) = (0, 0, 0);
    for given in get_strings(args, "paths") {
        let rp = match tree.root.resolve(given) {
            Ok(rp) => rp,
            Err(e) => return tool_error(e),
        };
        if rp.rel.is_empty() && tree.prefix.is_empty() {
            return tool_error(format!("{given}: is the top of the working tree, which is never ignored; give a path inside it"));
        }
        let top_rel = tree.top_rel(&rp.rel);
        let abs = tree.root.abs(&rp);
        let exists = std::fs::symlink_metadata(&abs).is_ok();
        let is_dir = rp.trailing_slash || tree.repo.is_dir(top_rel.as_bytes());
        let ig = match tree.repo.load_for(top_rel.as_bytes()) {
            Ok(ig) => ig,
            Err(e) => return tool_error(format!("{given}: cannot read the ignore files on its way: {e}")),
        };
        let tracked = tree.tracked(&top_rel, is_dir);
        let ex = ig.explain(top_rel.as_bytes(), is_dir);
        let d = ex.decision;
        let rule_ignores = d.is_ignored();
        let ignored = rule_ignores && !tracked;
        if tracked {
            n_tracked += 1;
        } else if ignored {
            n_ignored += 1;
        } else {
            n_not += 1;
        }
        let decide_len = d.excluded_dir.unwrap_or(top_rel.len());
        let overridden: Vec<Json> = ex
            .levels
            .iter()
            .find(|l| l.len == decide_len)
            .map(|l| l.matches.iter().skip(1).map(rule_json).collect())
            .unwrap_or_default();
        let excluded_dir = d.excluded_dir.map(|k| tree.root_rel(&top_rel[..k]));
        let name = format!("{}{}", rp.rel, if is_dir { "/" } else { "" });
        let explanation = match (tracked, d.matched, d.excluded_dir) {
            (true, Some(m), _) if rule_ignores => format!(
                "{name} is tracked by git, so ignore rules do not apply to it; {} would ignore it if it were not tracked.",
                rule_ref(&m)
            ),
            (true, _, _) => format!("{name} is tracked by git; ignore rules do not apply to tracked paths."),
            (false, Some(m), Some(_)) => {
                let dir = excluded_dir.clone().unwrap_or_default();
                let mut t = format!(
                    "{name} is ignored because its directory {dir}/ is excluded by {}, and git never looks inside an excluded directory",
                    rule_ref(&m)
                );
                if ex.unreachable.is_empty() {
                    t.push('.');
                } else {
                    let refs: Vec<String> = ex.unreachable.iter().map(rule_ref).collect();
                    t.push_str(&format!("; these matching rules are never applied: {}.", refs.join(", ")));
                }
                t
            }
            (false, Some(m), None) if m.pattern().negative() => {
                format!("{name} is not ignored: {} re-includes it.", rule_ref(&m))
            }
            (false, Some(m), None) => format!("{name} is ignored by {}.", rule_ref(&m)),
            (false, None, _) => format!("{name} is not ignored: no ignore rule matches it."),
        };
        let fix = if tracked && rule_ignores {
            Some(format!(
                "To make git stop tracking it while keeping the file on disk: git rm {}--cached -- {} and commit.",
                if is_dir { "-r " } else { "" },
                shell_quote(&rp.rel)
            ))
        } else if let (false, Some(m), Some(_)) = (tracked, d.matched, d.excluded_dir) {
            if ex.unreachable.iter().any(|u| u.pattern().negative()) {
                let (p, fix) = contents_pattern(&m);
                Some(format!(
                    "To re-include something inside {}/, exclude the directory's contents instead of the directory: change `{p}` to `{fix}` in {} (and re-include each subdirectory on the way down).",
                    excluded_dir.clone().unwrap_or_default(),
                    m.source()
                ))
            } else {
                None
            }
        } else {
            None
        };
        results.push(obj(vec![
            ("path", s(&rp.rel)),
            ("is_dir", b(is_dir)),
            ("exists", b(exists)),
            ("tracked", b(tracked)),
            ("ignored", b(ignored)),
            ("rule_ignores", b(rule_ignores)),
            ("decided_by", d.matched.as_ref().map_or(null(), rule_json)),
            ("excluded_dir", opt_s(excluded_dir)),
            ("overridden", arr(overridden)),
            ("unreachable", arr(ex.unreachable.iter().map(rule_json).collect())),
            ("explanation", s(explanation)),
            ("fix", opt_s(fix)),
        ]));
    }
    let mut parts = Vec::new();
    if n_ignored > 0 {
        parts.push(format!("{n_ignored} ignored"));
    }
    if n_not > 0 {
        parts.push(format!("{n_not} not ignored"));
    }
    if n_tracked > 0 {
        parts.push(format!("{n_tracked} tracked (ignore rules do not apply)"));
    }
    let mut summary = format!("{}: {}.", plural(results.len(), "path", "paths"), parts.join(", "));
    if results.len() == 1 {
        if let Some(Json::String(e)) = crate::val::get(&results[0], "explanation") {
            summary = e.clone();
        }
    }
    if !tree.is_git {
        summary.push_str(" Not a git repository: only .gitignore files were read.");
    }
    ToolResult::ok(summary, obj(vec![("repository", tree.info()), ("results", arr(results))]))
}

// ---------------------------------------------------------------------------
// gitignore_whatif
// ---------------------------------------------------------------------------

const INFO_EXCLUDE: &str = ".git/info/exclude";

/// Proposed contents of ignore files, keyed by the directory (top-relative)
/// of a `.gitignore`.
#[derive(Default)]
struct Overrides {
    dirs: BTreeMap<String, Vec<u8>>,
    info_exclude: Option<Vec<u8>>,
}

/// One edited file and the lines the edit adds.
struct Edited {
    /// As the caller named it (root-relative).
    file: String,
    /// The rule source name git reports for it.
    source: String,
    mode: &'static str,
    /// (line number, text) of the added pattern lines.
    added: Vec<(u32, String)>,
    dir_exists: bool,
    /// Base directory of the list ("" or "dir/"), for example paths.
    base: String,
}

fn lines_of(b: &[u8]) -> Vec<&[u8]> {
    if b.is_empty() {
        return Vec::new();
    }
    let mut v: Vec<&[u8]> = b.split(|&c| c == b'\n').collect();
    if b.ends_with(b"\n") {
        v.pop();
    }
    v
}

fn is_pattern_line(l: &[u8]) -> bool {
    let t = l.strip_suffix(b"\r").unwrap_or(l);
    !t.iter().all(|c| *c == b' ') && !t.starts_with(b"#")
}

fn gitignore_whatif() -> Tool {
    let input = format!(
        r#"{{"type":"object","properties":{{"root":{{"type":"string","description":"{ROOT_DESCRIPTION}"}},"edits":{{"type":"array","minItems":1,"maxItems":50,"description":"Proposed changes, applied in order. Nothing is written to disk.","items":{{"type":"object","properties":{{"file":{{"type":"string","minLength":1,"description":"A .gitignore file (e.g. \".gitignore\", \"web/.gitignore\"; it need not exist yet) or \".git/info/exclude\"."}},"append":{{"type":"string","description":"Lines to add at the end of the file."}},"replace":{{"type":"string","description":"The whole new contents of the file."}}}},"required":["file"],"additionalProperties":false}}}},"limit":{{"type":"integer","minimum":1,"maximum":1000,"description":"Most entries listed per category (default 100); counts are always complete."}},"ignore_case":{{"type":"boolean","description":"{IGNORE_CASE_DESCRIPTION}"}},"git_version":{{"type":"string","description":"{}"}}}},"required":["edits"],"additionalProperties":false}}"#,
        GIT_VERSION_DESCRIPTION.replace('"', "\\\"")
    );
    let change = format!(
        r#"{{"type":"object","properties":{{"path":{{"type":"string"}},"is_dir":{{"type":"boolean","description":"A directory whose own verdict changed; files counts the untracked files inside it that change with it (they are not listed one by one)."}},"files":{{"type":"integer"}},"sample":{{"type":"array","items":{{"type":"string"}},"description":"For a directory: the first few of the files that change with it."}},"rule":{{"anyOf":[{RULE_SCHEMA},{{"type":"null"}}],"description":"The rule that decides after the edit (for newly_ignored) or decided before it (for newly_included)."}}}},"required":["path","is_dir","files","sample","rule"],"additionalProperties":false}}"#
    );
    let output = format!(
        r#"{{"type":"object","properties":{{"repository":{REPOSITORY_SCHEMA},
"edits":{{"type":"array","items":{{"type":"object","properties":{{"file":{{"type":"string"}},"source":{{"type":"string"}},"mode":{{"enum":["append","replace"]}},"added_rules":{{"type":"array","items":{{"type":"object","properties":{{"line":{{"type":"integer"}},"pattern":{{"type":"string"}}}},"required":["line","pattern"],"additionalProperties":false}}}},"directory_exists":{{"type":"boolean"}}}},"required":["file","source","mode","added_rules","directory_exists"],"additionalProperties":false}}}},
"newly_ignored":{{"type":"array","items":{change}}},
"newly_included":{{"type":"array","items":{change}}},
"tracked_unaffected":{{"type":"array","description":"Tracked files whose rule verdict changes: git keeps tracking them, so the edit does not change what git commits or shows for them.","items":{{"type":"object","properties":{{"path":{{"type":"string"}},"rule_ignores_before":{{"type":"boolean"}},"rule_ignores_after":{{"type":"boolean"}}}},"required":["path","rule_ignores_before","rule_ignores_after"],"additionalProperties":false}}}},
"rules_matching_nothing":{{"type":"array","description":"Added rules that decide no existing path after the edit.","items":{{"type":"object","properties":{{"source":{{"type":"string"}},"line":{{"type":"integer"}},"pattern":{{"type":"string"}},"hint":{{"type":"string"}}}},"required":["source","line","pattern","hint"],"additionalProperties":false}}}},
"counts":{{"type":"object","properties":{{"newly_ignored_files":{{"type":"integer"}},"newly_included_files":{{"type":"integer"}},"tracked_unaffected":{{"type":"integer"}},"entries_scanned":{{"type":"integer"}},"directories_skipped":{{"type":"integer","description":"Directories excluded both before and after the edit: nothing inside them can change, so they are not entered."}}}},"required":["newly_ignored_files","newly_included_files","tracked_unaffected","entries_scanned","directories_skipped"],"additionalProperties":false}},
"truncated":{{"type":"boolean","description":"Some list was cut at limit."}},
"complete":{{"type":"boolean","description":"False when the walk stopped after {MAX_WALK_ENTRIES} entries."}}
}},"required":["repository","edits","newly_ignored","newly_included","tracked_unaffected","rules_matching_nothing","counts","truncated","complete"],"additionalProperties":false}}"#
    );
    Tool::new(
        "gitignore_whatif",
        "Preview what a .gitignore edit changes",
        "Before you edit a .gitignore (or .git/info/exclude), call this with the proposed change: it walks the working tree with the current and the proposed rules, exactly as git decides, and lists the files that would become ignored, the files that would stop being ignored, tracked files the rule cannot affect (git keeps tracking them; they need `git rm --cached`), and added rules that match nothing (for example a `!` re-include inside an excluded directory, which git never applies). Nothing is written to disk.",
        &input,
        whatif_handler,
    )
    .output_schema(&output)
    .read_only()
    .idempotent()
}

/// What decided one path on one side, without borrowing the rules.
#[derive(Clone)]
struct Verdict {
    ignored: bool,
    rule: Option<(String, u32, String, bool)>,
}

impl Verdict {
    fn of(d: &ignorespec::Decision<'_>) -> Verdict {
        Verdict {
            ignored: d.is_ignored(),
            rule: d.matched.map(|m| {
                (m.source().to_string(), m.line(), lossy(&m.pattern().display()), m.pattern().negative())
            }),
        }
    }

    fn rule_json(&self) -> Json {
        match &self.rule {
            Some((src, line, pat, neg)) => obj(vec![
                ("source", s(src)),
                ("line", n(*line as usize)),
                ("pattern", s(pat)),
                ("negative", b(*neg)),
            ]),
            None => null(),
        }
    }
}

struct Walk<'a> {
    tree: &'a GitTree,
    ov: &'a Overrides,
    before: Ignore,
    after: Ignore,
    /// Sources of the edited files, to tally decisions by added rules.
    edited_sources: BTreeSet<String>,
    tally: HashMap<(String, u32), usize>,
    entries: usize,
    skipped: usize,
    complete: bool,
    newly_ignored: Vec<Json>,
    newly_included: Vec<Json>,
    tracked: Vec<Json>,
    n_ignored: usize,
    n_included: usize,
    n_tracked: usize,
    n_tracked_to_ignored: usize,
    limit: usize,
    truncated: bool,
}

/// A directory whose verdict flips, collecting the files that flip with it.
struct Flip {
    files: usize,
    /// The first few of those files (root-relative).
    sample: Vec<String>,
}

/// How many files of a flipped directory are named in `sample`.
const SAMPLE: usize = 5;

impl Walk<'_> {
    fn per_dir(&self, dir: &str, after: bool) -> std::io::Result<Option<Vec<u8>>> {
        if after {
            if let Some(c) = self.ov.dirs.get(dir) {
                return Ok(Some(c.clone()));
            }
        }
        let p = if dir.is_empty() { self.tree.repo.top.join(".gitignore") } else { self.tree.repo.top.join(dir).join(".gitignore") };
        read_file(&p, false)
    }

    fn push_change(&mut self, newly_ignored: bool, entry: Json, files: usize) {
        let (list, count) = if newly_ignored {
            (&mut self.newly_ignored, &mut self.n_ignored)
        } else {
            (&mut self.newly_included, &mut self.n_included)
        };
        *count += files;
        if list.len() < self.limit {
            list.push(entry);
        } else {
            self.truncated = true;
        }
    }

    fn walk(&mut self, dir: &mut String, ex_b: bool, ex_a: bool, mut flip: Option<&mut Flip>) -> std::io::Result<()> {
        let abs = if dir.is_empty() { self.tree.repo.top.clone() } else { self.tree.repo.top.join(&*dir) };
        let mut entries: Vec<(String, bool)> = Vec::new();
        let rd = match std::fs::read_dir(&abs) {
            Ok(rd) => rd,
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => return Ok(()),
            Err(e) => return Err(e),
        };
        let icase = self.tree.ignore_case();
        for e in rd {
            let e = e?;
            let name = e.file_name().to_string_lossy().into_owned();
            let skip = if icase { name.eq_ignore_ascii_case(".git") } else { name == ".git" };
            if !skip {
                entries.push((name, e.file_type()?.is_dir()));
            }
        }
        // git's order: bytewise, a directory sorting as "name/"
        entries.sort_by(|a, b| {
            let ka = a.0.bytes().chain(a.1.then_some(b'/'));
            let kb = b.0.bytes().chain(b.1.then_some(b'/'));
            ka.cmp(kb)
        });
        let len = dir.len();
        for (name, is_dir) in entries {
            self.entries += 1;
            if self.entries > MAX_WALK_ENTRIES {
                self.complete = false;
                return Ok(());
            }
            if len > 0 {
                dir.push('/');
            }
            dir.push_str(&name);
            let (vb, va) = {
                let db = self.before.decide(dir.as_bytes(), is_dir);
                let da = self.after.decide(dir.as_bytes(), is_dir);
                if let Some(m) = da.matched {
                    if self.edited_sources.contains(m.source()) {
                        *self.tally.entry((m.source().to_string(), m.line())).or_default() += 1;
                    }
                }
                let differ = db.is_ignored() != da.is_ignored();
                let vb = if differ { Verdict::of(&db) } else { Verdict { ignored: db.is_ignored(), rule: None } };
                let va = if differ { Verdict::of(&da) } else { Verdict { ignored: da.is_ignored(), rule: None } };
                (vb, va)
            };
            let nested_repo = is_dir && std::fs::symlink_metadata(self.tree.repo.top.join(&*dir).join(".git")).is_ok();
            if is_dir && !nested_repo {
                if vb.ignored && va.ignored {
                    self.skipped += 1;
                } else {
                    let pushed_b = !vb.ignored && !ex_b && self.load(dir, false)?;
                    let pushed_a = !va.ignored && !ex_a && self.load(dir, true)?;
                    if vb.ignored != va.ignored && flip.is_none() {
                        let mut f = Flip { files: 0, sample: Vec::new() };
                        self.walk(dir, ex_b || vb.ignored, ex_a || va.ignored, Some(&mut f))?;
                        if f.files > 0 {
                            let to_ignored = va.ignored;
                            let rule = if to_ignored { va.rule_json() } else { vb.rule_json() };
                            let path = self.tree.root_rel(dir);
                            let sample = arr(f.sample.iter().map(s).collect());
                            let entry = obj(vec![("path", s(path)), ("is_dir", b(true)), ("files", n(f.files)), ("sample", sample), ("rule", rule)]);
                            self.push_change(to_ignored, entry, f.files);
                        }
                    } else {
                        self.walk(dir, ex_b || vb.ignored, ex_a || va.ignored, flip.as_deref_mut())?;
                    }
                    if pushed_b {
                        self.before.remove_dir_list(dir.as_bytes());
                    }
                    if pushed_a {
                        self.after.remove_dir_list(dir.as_bytes());
                    }
                }
            } else if vb.ignored != va.ignored {
                let tracked = self.tree.tracked(dir, is_dir);
                if tracked {
                    self.n_tracked += 1;
                    self.n_tracked_to_ignored += va.ignored as usize;
                    if self.tracked.len() < self.limit {
                        self.tracked.push(obj(vec![
                            ("path", s(self.tree.root_rel(dir))),
                            ("rule_ignores_before", b(vb.ignored)),
                            ("rule_ignores_after", b(va.ignored)),
                        ]));
                    } else {
                        self.truncated = true;
                    }
                } else if let Some(f) = flip.as_deref_mut() {
                    f.files += 1;
                    if f.sample.len() < SAMPLE {
                        f.sample.push(self.tree.root_rel(dir));
                    }
                } else {
                    let to_ignored = va.ignored;
                    let rule = if to_ignored { va.rule_json() } else { vb.rule_json() };
                    let entry = obj(vec![
                        ("path", s(self.tree.root_rel(dir))),
                        ("is_dir", b(is_dir)),
                        ("files", n(1)),
                        ("sample", arr(Vec::new())),
                        ("rule", rule),
                    ]);
                    self.push_change(to_ignored, entry, 1);
                }
            }
            dir.truncate(len);
            if !self.complete {
                return Ok(());
            }
        }
        Ok(())
    }

    /// Push the per-directory list of `dir` on one side; true if there was one.
    fn load(&mut self, dir: &str, after: bool) -> std::io::Result<bool> {
        match self.per_dir(dir, after)? {
            Some(c) => {
                let ig = if after { &mut self.after } else { &mut self.before };
                ig.add_gitignore(dir.as_bytes(), &c);
                Ok(true)
            }
            None => Ok(false),
        }
    }
}

fn whatif_handler(args: &Json) -> ToolResult {
    let tree = match GitTree::open(args) {
        Ok(t) => t,
        Err(e) => return tool_error(e),
    };
    let limit = get_usize(args, "limit").unwrap_or(100).clamp(1, 1000);
    // Build the proposed contents.
    let mut ov = Overrides::default();
    let mut edited: Vec<Edited> = Vec::new();
    for (i, e) in get_array(args, "edits").iter().enumerate() {
        let file = get_str(e, "file").unwrap_or("");
        let (append, replace) = (get_str(e, "append"), get_str(e, "replace"));
        let (mode, text) = match (append, replace) {
            (Some(a), None) => ("append", a),
            (None, Some(r)) => ("replace", r),
            _ => return tool_error(format!("edits[{i}]: give exactly one of append or replace")),
        };
        let rp = match tree.root.resolve(file) {
            Ok(rp) => rp,
            Err(e) => return tool_error(format!("edits[{i}].file: {e}")),
        };
        let top_rel = tree.top_rel(&rp.rel);
        let (key, source, base, current) = if rp.rel == INFO_EXCLUDE || top_rel == INFO_EXCLUDE {
            let Some(common) = tree.repo.common_dir.clone() else {
                return tool_error(format!("edits[{i}].file: {INFO_EXCLUDE} needs a git repository, and {} is not in one", tree.root.dir.display()));
            };
            let cur = match &ov.info_exclude {
                Some(c) => Some(c.clone()),
                None => match read_file(&common.join("info/exclude"), true) {
                    Ok(c) => c,
                    Err(e) => return tool_error(format!("edits[{i}].file: {e}")),
                },
            };
            (None, INFO_EXCLUDE.to_string(), String::new(), cur)
        } else if top_rel == ".gitignore" || top_rel.ends_with("/.gitignore") {
            if top_rel.split('/').any(|c| c == ".git") {
                return tool_error(format!("edits[{i}].file: {file} is inside .git"));
            }
            let dir = top_rel.strip_suffix(".gitignore").unwrap_or("").trim_end_matches('/').to_string();
            let cur = match ov.dirs.get(&dir) {
                Some(c) => Some(c.clone()),
                None => match read_file(&tree.repo.top.join(&top_rel), false) {
                    Ok(c) => c,
                    Err(e) => return tool_error(format!("edits[{i}].file: {e}")),
                },
            };
            let base = if dir.is_empty() { String::new() } else { format!("{dir}/") };
            (Some(dir), top_rel.clone(), base, cur)
        } else {
            return tool_error(format!(
                "edits[{i}].file: {file} is not an ignore file; give a .gitignore (e.g. \".gitignore\" or \"web/.gitignore\") or \"{INFO_EXCLUDE}\""
            ));
        };
        let old = current.unwrap_or_default();
        let new: Vec<u8> = if mode == "append" {
            let mut v = old.clone();
            if !v.is_empty() && !v.ends_with(b"\n") {
                v.push(b'\n');
            }
            v.extend_from_slice(text.as_bytes());
            if !text.is_empty() && !text.ends_with('\n') {
                v.push(b'\n');
            }
            v
        } else {
            text.as_bytes().to_vec()
        };
        let old_lines: BTreeSet<&[u8]> = lines_of(&old).into_iter().collect();
        let first_new = if mode == "append" { lines_of(&old).len() } else { 0 };
        let added: Vec<(u32, String)> = lines_of(&new)
            .into_iter()
            .enumerate()
            .skip(first_new)
            .filter(|(_, l)| is_pattern_line(l) && (mode == "append" || !old_lines.contains(l)))
            .map(|(k, l)| (k as u32 + 1, lossy(l)))
            .collect();
        let dir_exists = match &key {
            Some(d) => tree.repo.top.join(d).is_dir(),
            None => true,
        };
        match key {
            Some(d) => {
                ov.dirs.insert(d, new);
            }
            None => ov.info_exclude = Some(new),
        }
        // a later edit of the same file supersedes the earlier record's lines
        edited.retain(|x| x.source != source);
        edited.push(Edited { file: rp.rel.clone(), source, mode, added, dir_exists, base });
    }

    // The two rule sets.
    let mut after = tree.repo.base.clone();
    if let Some(c) = ov.dirs.get("") {
        after.remove_dir_list(b"");
        after.add_gitignore(b"", c);
    }
    if let Some(c) = &ov.info_exclude {
        after.set_info_exclude(c);
    }
    let mut w = Walk {
        tree: &tree,
        ov: &ov,
        before: tree.repo.base.clone(),
        after,
        edited_sources: edited.iter().map(|e| e.source.clone()).collect(),
        tally: HashMap::new(),
        entries: 0,
        skipped: 0,
        complete: true,
        newly_ignored: Vec::new(),
        newly_included: Vec::new(),
        tracked: Vec::new(),
        n_ignored: 0,
        n_included: 0,
        n_tracked: 0,
        n_tracked_to_ignored: 0,
        limit,
        truncated: false,
    };
    // Descend from the top to the root (when the root is below the top).
    let mut dir = String::new();
    let (mut ex_b, mut ex_a) = (false, false);
    let mut skip_all = false;
    if !tree.prefix.is_empty() {
        for comp in tree.prefix.split('/') {
            if !dir.is_empty() {
                dir.push('/');
            }
            dir.push_str(comp);
            let vb = w.before.decide(dir.as_bytes(), true).is_ignored();
            let va = w.after.decide(dir.as_bytes(), true).is_ignored();
            ex_b |= vb;
            ex_a |= va;
            if ex_b && ex_a {
                skip_all = true;
                break;
            }
            let r = (|| -> std::io::Result<()> {
                if !ex_b {
                    w.load(&dir, false)?;
                }
                if !ex_a {
                    w.load(&dir, true)?;
                }
                Ok(())
            })();
            if let Err(e) = r {
                return tool_error(format!("cannot read {}/.gitignore: {e}", dir));
            }
        }
    }
    if !skip_all {
        if let Err(e) = w.walk(&mut dir, ex_b, ex_a, None) {
            return tool_error(format!("cannot walk the working tree: {e}"));
        }
    }

    // Added rules that decide nothing.
    let mut nothing = Vec::new();
    let after_rules = {
        let mut a = tree.repo.base.clone();
        if let Some(c) = ov.dirs.get("") {
            a.remove_dir_list(b"");
            a.add_gitignore(b"", c);
        }
        if let Some(c) = &ov.info_exclude {
            a.set_info_exclude(c);
        }
        a
    };
    for e in &edited {
        for (line, text) in &e.added {
            if w.tally.get(&(e.source.clone(), *line)).copied().unwrap_or(0) > 0 {
                continue;
            }
            let hint = example_hint(&tree, &ov, &after_rules, &e.base, text, &e.source, *line)
                .unwrap_or_else(|| {
                    if e.dir_exists {
                        "No existing file or directory is decided by this rule: it names nothing that exists yet, a later rule overrides it, or a directory above what it names is already excluded.".to_string()
                    } else {
                        format!("The directory of {} does not exist, so the rule has nothing to apply to.", e.source)
                    }
                });
            nothing.push(obj(vec![
                ("source", s(&e.source)),
                ("line", n(*line as usize)),
                ("pattern", s(text)),
                ("hint", s(hint)),
            ]));
        }
    }

    let edits_json: Vec<Json> = edited
        .iter()
        .map(|e| {
            obj(vec![
                ("file", s(&e.file)),
                ("source", s(&e.source)),
                ("mode", s(e.mode)),
                (
                    "added_rules",
                    arr(e.added.iter().map(|(l, t)| obj(vec![("line", n(*l as usize)), ("pattern", s(t))])).collect()),
                ),
                ("directory_exists", b(e.dir_exists)),
            ])
        })
        .collect();

    let mut summary = format!(
        "With the edit, {} become ignored and {} stop being ignored",
        plural(w.n_ignored, "file would", "files would"),
        plural(w.n_included, "file would", "files would")
    );
    if w.n_tracked > 0 {
        summary.push_str(&format!(
            "; the verdict of {} changes too, which has no effect while git tracks {}",
            plural(w.n_tracked, "tracked file", "tracked files"),
            if w.n_tracked == 1 { "it" } else { "them" }
        ));
        if w.n_tracked_to_ignored > 0 {
            summary.push_str(" (`git rm --cached` stops tracking a file and keeps it on disk)");
        }
    }
    summary.push('.');
    if !nothing.is_empty() {
        summary.push_str(&format!(" {} no existing path.", plural(nothing.len(), "added rule decides", "added rules decide")));
    }
    if !w.complete {
        summary.push_str(&format!(" The walk stopped after {MAX_WALK_ENTRIES} entries; counts are partial."));
    }
    let structured = obj(vec![
        ("repository", tree.info()),
        ("edits", arr(edits_json)),
        ("newly_ignored", arr(std::mem::take(&mut w.newly_ignored))),
        ("newly_included", arr(std::mem::take(&mut w.newly_included))),
        ("tracked_unaffected", arr(std::mem::take(&mut w.tracked))),
        ("rules_matching_nothing", arr(nothing)),
        (
            "counts",
            obj(vec![
                ("newly_ignored_files", n(w.n_ignored)),
                ("newly_included_files", n(w.n_included)),
                ("tracked_unaffected", n(w.n_tracked)),
                ("entries_scanned", n(w.entries.min(MAX_WALK_ENTRIES))),
                ("directories_skipped", n(w.skipped)),
            ]),
        ),
        ("truncated", b(w.truncated)),
        ("complete", b(w.complete)),
    ]);
    ToolResult::ok(summary, structured)
}

/// For a rule without wildcards, explain the path it names under the
/// proposed rules: why git does not apply it there.
fn example_hint(tree: &GitTree, ov: &Overrides, after: &Ignore, base: &str, text: &str, source: &str, line: u32) -> Option<String> {
    let t = text.trim_end_matches([' ', '\r']);
    let negative = t.starts_with('!');
    let t = t.strip_prefix('!').unwrap_or(t);
    if t.is_empty() || t.contains(['*', '?', '[', '\\']) {
        return None;
    }
    let is_dir_pat = t.ends_with('/');
    let t = t.trim_start_matches('/').trim_end_matches('/');
    if t.is_empty() || t.split('/').any(|c| c.is_empty() || c == "." || c == "..") {
        return None;
    }
    let path = format!("{base}{t}");
    // the rules that apply to the path: the base plus each directory's list
    let mut ig = after.clone();
    let mut at = String::new();
    for comp in path.split('/').collect::<Vec<_>>().split_last()?.1 {
        if !at.is_empty() {
            at.push('/');
        }
        at.push_str(comp);
        let content = match ov.dirs.get(&at) {
            Some(c) => Some(c.clone()),
            None => read_file(&tree.repo.top.join(&at).join(".gitignore"), false).ok().flatten(),
        };
        if let Some(c) = content {
            ig.add_gitignore(at.as_bytes(), &c);
        }
    }
    let is_dir = is_dir_pat || tree.repo.top.join(&path).is_dir();
    let ex = ig.explain(path.as_bytes(), is_dir);
    let d = ex.decision;
    let m = d.matched?;
    let k = d.excluded_dir?;
    if m.pattern().negative() {
        return None;
    }
    let dir = tree.root_rel(&path[..k]);
    let (p, fix) = contents_pattern(&m);
    let applies = format!("{source}:{line}");
    Some(if negative {
        format!(
            "git never applies {applies}: the directory {dir}/ is excluded by {}, and git does not look inside an excluded directory. Change `{p}` to `{fix}` (re-including each subdirectory on the way down) so the `!` can take effect.",
            rule_ref(&m)
        )
    } else {
        format!("Redundant: the directory {dir}/ is already excluded by {}, so everything inside it is ignored anyway.", rule_ref(&m))
    })
}

// ---------------------------------------------------------------------------
// codeowners_lookup
// ---------------------------------------------------------------------------

/// Where GitHub looks for CODEOWNERS, in order; it uses the first it finds.
pub const CODEOWNERS_LOCATIONS: [&str; 3] = [".github/CODEOWNERS", "CODEOWNERS", "docs/CODEOWNERS"];

fn codeowners_lookup() -> Tool {
    let input = format!(
        r#"{{"type":"object","properties":{{"root":{{"type":"string","description":"{ROOT_DESCRIPTION} Treated as the repository root."}},"codeowners_path":{{"type":"string","description":"A CODEOWNERS file to read instead of GitHub's search (.github/CODEOWNERS, then CODEOWNERS, then docs/CODEOWNERS)."}},"codeowners_text":{{"type":"string","description":"CODEOWNERS contents to use instead of a file (e.g. a proposed edit)."}},"paths":{}}},"required":["paths"],"additionalProperties":false}}"#,
        schema_paths("Repository-relative paths to look up (they need not exist).")
    );
    let rule = r#"{"type":"object","properties":{"line":{"type":"integer"},"pattern":{"type":"string"},"owners":{"type":"array","items":{"type":"string"}}},"required":["line","pattern","owners"],"additionalProperties":false}"#;
    let output = format!(
        r#"{{"type":"object","properties":{{
"file":{{"type":["string","null"],"description":"The CODEOWNERS file used (root-relative), \"codeowners_text\", or null when there is none."}},
"ignored_files":{{"type":"array","items":{{"type":"string"}},"description":"Other CODEOWNERS files that exist but GitHub does not use, because an earlier location wins."}},
"rules":{{"type":"integer"}},
"errors":{{"type":"array","items":{{"type":"object","properties":{{"line":{{"type":"integer"}},"message":{{"type":"string"}},"text":{{"type":"string"}}}},"required":["line","message","text"],"additionalProperties":false}},"description":"Lines GitHub skips because of invalid syntax."}},
"warnings":{{"type":"array","items":{{"type":"string"}}}},
"results":{{"type":"array","items":{{"type":"object","properties":{{
"path":{{"type":"string"}},
"owners":{{"type":"array","items":{{"type":"string"}},"description":"GitHub's code owners; empty when unowned."}},
"rule":{{"anyOf":[{rule},{{"type":"null"}}],"description":"The deciding line: the last one that matches."}},
"overridden":{{"type":"array","items":{rule},"description":"Earlier lines that also match but lose to the last match (at most 10)."}},
"divergence":{{"anyOf":[{{"type":"null"}},{{"type":"object","properties":{{"kind":{{"enum":["github_unowned","gitignore_unowned","different_owner"]}},"gitignore_owners":{{"type":"array","items":{{"type":"string"}}}},"gitignore_rule":{{"anyOf":[{rule},{{"type":"null"}}]}},"note":{{"type":"string"}}}},"required":["kind","gitignore_owners","gitignore_rule","note"],"additionalProperties":false}}],"description":"Where tools that read CODEOWNERS with gitignore semantics (GitLab-style linters, the `ignore` crate) disagree with GitHub."}},
"explanation":{{"type":"string"}}
}},"required":["path","owners","rule","overridden","divergence","explanation"],"additionalProperties":false}}}}
}},"required":["file","ignored_files","rules","errors","warnings","results"],"additionalProperties":false}}"#
    );
    Tool::new(
        "codeowners_lookup",
        "Who owns this path under CODEOWNERS",
        "Resolves GitHub's code owners for each path from the repository's CODEOWNERS (GitHub's search order: .github/, root, docs/), with the deciding line (the LAST matching line wins, not the first), earlier matching lines it overrides, lines GitHub skips as invalid (`!` negation, `[ ]` ranges), and where gitignore-style readers disagree with GitHub (`apps/*` on GitHub owns only direct children of apps/). Use it instead of reading CODEOWNERS yourself when you need to know who must review a change, or to check a CODEOWNERS edit (pass codeowners_text).",
        &input,
        codeowners_handler,
    )
    .output_schema(&output)
    .read_only()
    .idempotent()
}

fn owners_json(owners: &[String]) -> Json {
    arr(owners.iter().map(s).collect())
}

fn co_rule_json(r: &codeowners::Rule) -> Json {
    obj(vec![("line", n(r.line())), ("pattern", s(r.pattern())), ("owners", owners_json(r.owners()))])
}

/// A repository-relative path for CODEOWNERS: no leading `./` or `/`.
fn co_path(given: &str, root: Option<&Root>) -> Result<String, String> {
    if let Some(r) = root {
        let rp = r.resolve(given)?;
        if rp.rel.is_empty() {
            return Err(format!("{given}: give a path inside the repository"));
        }
        return Ok(rp.rel);
    }
    if given.starts_with('/') {
        return Err(format!("{given}: give a repository-relative path"));
    }
    let mut parts = Vec::new();
    for c in given.split('/') {
        match c {
            "" | "." => {}
            ".." => return Err(format!("{given}: '..' is not allowed")),
            c => parts.push(c),
        }
    }
    if parts.is_empty() {
        return Err(format!("{given}: give a path inside the repository"));
    }
    Ok(parts.join("/"))
}

fn codeowners_handler(args: &Json) -> ToolResult {
    use codeowners::{Dialect as Co, Hazard, Ruleset};
    let mut warnings: Vec<String> = Vec::new();
    let mut ignored_files: Vec<String> = Vec::new();
    let text_arg = get_str(args, "codeowners_text");
    let path_arg = get_str(args, "codeowners_path");
    if text_arg.is_some() && path_arg.is_some() {
        return tool_error("give codeowners_text or codeowners_path, not both");
    }
    // The root is needed for files, and to check paths when it is given.
    let root = if text_arg.is_none() || get_str(args, "root").is_some() {
        match Root::from_args(args) {
            Ok(r) => Some(r),
            Err(e) => return tool_error(e),
        }
    } else {
        None
    };
    let (file, text): (Option<String>, String) = if let Some(t) = text_arg {
        (Some("codeowners_text".into()), t.to_string())
    } else {
        let root = root.as_ref().expect("root is set without codeowners_text");
        let candidates: Vec<String> = match path_arg {
            Some(p) => match root.resolve(p) {
                Ok(rp) => vec![rp.rel],
                Err(e) => return tool_error(format!("codeowners_path: {e}")),
            },
            None => CODEOWNERS_LOCATIONS.iter().map(|s| s.to_string()).collect(),
        };
        let mut found: Option<(String, Vec<u8>)> = None;
        for c in &candidates {
            let p = root.dir.join(c);
            let meta = std::fs::metadata(&p);
            if let Ok(m) = &meta {
                if m.is_file() && m.len() as usize >= CODEOWNERS_MAX_BYTES {
                    if found.is_none() {
                        return tool_error(format!(
                            "{c} is {} bytes; GitHub does not load a CODEOWNERS file of 3 MB or more, so no path has code owners",
                            m.len()
                        ));
                    }
                    ignored_files.push(c.clone());
                    continue;
                }
            }
            match read_file(&p, true) {
                Ok(Some(bytes)) => {
                    if found.is_none() {
                        found = Some((c.clone(), bytes));
                    } else {
                        ignored_files.push(c.clone());
                    }
                }
                Ok(None) => {
                    if path_arg.is_some() {
                        return tool_error(format!("codeowners_path: {c} does not exist or is not a file"));
                    }
                }
                Err(e) => return tool_error(format!("{c}: {e}")),
            }
        }
        match found {
            Some((f, bytes)) => {
                if !ignored_files.is_empty() {
                    warnings.push(format!(
                        "GitHub uses {f} and ignores {}: it reads only the first of .github/CODEOWNERS, CODEOWNERS, docs/CODEOWNERS.",
                        ignored_files.join(", ")
                    ));
                }
                match String::from_utf8(bytes) {
                    Ok(t) => (Some(f), t),
                    Err(e) => (Some(f), String::from_utf8_lossy(e.as_bytes()).into_owned()),
                }
            }
            None => (None, String::new()),
        }
    };
    if text.len() >= CODEOWNERS_MAX_BYTES {
        return tool_error("the CODEOWNERS text is 3 MB or more; GitHub does not load such a file");
    }

    // Lines GitHub skips: each line parses on its own, so test them one by one.
    let mut errors = Vec::new();
    let mut clean = String::with_capacity(text.len());
    let mut singles: Vec<Option<Ruleset>> = Vec::new();
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            clean.push('\n');
        }
        match Ruleset::parse(line) {
            Ok(rs) => {
                clean.push_str(line);
                singles.push(if rs.rules().is_empty() { None } else { Some(rs) });
            }
            Err(e) => {
                errors.push(obj(vec![("line", n(i + 1)), ("message", s(e.message)), ("text", s(line.trim_end_matches('\r')))]));
                singles.push(None);
            }
        }
    }
    let rules = match Ruleset::parse(&clean) {
        Ok(r) => r,
        Err(e) => return tool_error(format!("line {}: {}", e.line, e.message)),
    };
    for r in rules.rules() {
        for o in r.owners() {
            let looks_ok = (o.starts_with('@') && o.len() > 1) || (o.contains('@') && !o.starts_with('@'));
            if !looks_ok {
                warnings.push(format!(
                    "line {}: owner {o:?} is not @user, @org/team or an email address; GitHub cannot resolve it",
                    r.line()
                ));
            }
        }
    }
    if file.is_none() {
        warnings.push("No CODEOWNERS file in .github/, the repository root or docs/: no path has code owners.".into());
    }

    let mut results = Vec::new();
    let (mut owned, mut unowned, mut divergent) = (0, 0, 0);
    for given in get_strings(args, "paths") {
        let path = match co_path(given, root.as_ref()) {
            Ok(p) => p,
            Err(e) => return tool_error(e),
        };
        let rule = rules.matching_rule(Co::GitHub, &path);
        let owners: Vec<String> = rule.map(|r| r.owners().to_vec()).unwrap_or_default();
        let winner_line = rule.map(|r| r.line());
        let mut overridden = Vec::new();
        for (idx, single) in singles.iter().enumerate().rev() {
            let Some(rs) = single else { continue };
            if Some(idx + 1) == winner_line {
                continue;
            }
            if winner_line.is_some_and(|w| idx + 1 > w) {
                continue;
            }
            if let Some(r) = rs.matching_rule(Co::GitHub, &path) {
                let mut j = co_rule_json(r);
                if let Json::Object(pairs) = &mut j {
                    pairs[0].1 = n(idx + 1);
                }
                overridden.push(j);
                if overridden.len() == 10 {
                    break;
                }
            }
        }
        let divergence = rules.divergence(&path).map(|h| {
            let gi = rules.matching_rule(Co::Gitignore, &path);
            let (kind, note) = match h {
                Hazard::GithubUnowned => (
                    "github_unowned",
                    "GitHub leaves this path without code owners, but gitignore-style readers assign the owners shown; on GitHub a pattern like `dir/*` covers only the direct children of dir/ (use `dir/` or `dir/**` for everything below).",
                ),
                Hazard::GitignoreUnowned => (
                    "gitignore_unowned",
                    "GitHub assigns code owners, but gitignore-style readers leave this path unowned.",
                ),
                Hazard::DifferentOwner => (
                    "different_owner",
                    "GitHub and gitignore-style readers pick different lines, so they name different owners.",
                ),
            };
            let mut note = note.to_string();
            if let Some(dir) = gi.and_then(|r| r.pattern().strip_suffix("/*")) {
                if h != Hazard::GithubUnowned {
                    note.push_str(&format!(
                        " On GitHub `{dir}/*` covers only the direct children of {dir}/; use `{dir}/` to own everything below it."
                    ));
                }
            }
            obj(vec![
                ("kind", s(kind)),
                ("gitignore_owners", owners_json(gi.map(|r| r.owners()).unwrap_or(&[]))),
                ("gitignore_rule", gi.map_or(null(), co_rule_json)),
                ("note", s(note)),
            ])
        });
        if divergence.is_some() {
            divergent += 1;
        }
        let explanation = match rule {
            Some(r) if r.owners().is_empty() => {
                unowned += 1;
                format!(
                    "{path} has no code owners: line {} `{}` matches last and lists no owners, so any user with write access can approve.",
                    r.line(),
                    r.pattern()
                )
            }
            Some(r) => {
                owned += 1;
                let mut t = format!("{path} is owned by {} (line {} `{}`, the last matching line).", r.owners().join(" "), r.line(), r.pattern());
                if !overridden.is_empty() {
                    t.push_str(&format!(" It overrides {} earlier matching {}.", overridden.len(), if overridden.len() == 1 { "line" } else { "lines" }));
                }
                t
            }
            None => {
                unowned += 1;
                format!("{path} has no code owners: no CODEOWNERS line matches it.")
            }
        };
        results.push(obj(vec![
            ("path", s(&path)),
            ("owners", owners_json(&owners)),
            ("rule", rule.map_or(null(), co_rule_json)),
            ("overridden", arr(overridden)),
            ("divergence", divergence.unwrap_or(Json::Null)),
            ("explanation", s(explanation)),
        ]));
    }
    let mut summary = if results.len() == 1 {
        match crate::val::get(&results[0], "explanation") {
            Some(Json::String(e)) => e.clone(),
            _ => String::new(),
        }
    } else {
        format!("{}: {owned} owned, {unowned} without code owners.", plural(results.len(), "path", "paths"))
    };
    if divergent > 0 {
        summary.push_str(&format!(" {} read differently by gitignore-style tools.", plural(divergent, "path is", "paths are")));
    }
    if !errors.is_empty() {
        summary.push_str(&format!(" GitHub skips {} with invalid syntax.", plural(errors.len(), "line", "lines")));
    }
    if file.is_none() {
        summary.push_str(" There is no CODEOWNERS file.");
    }
    let structured = obj(vec![
        ("file", opt_s(file)),
        ("ignored_files", arr(ignored_files.into_iter().map(s).collect())),
        ("rules", n(rules.rules().len())),
        ("errors", arr(errors)),
        ("warnings", arr(warnings.into_iter().map(s).collect())),
        ("results", arr(results)),
    ]);
    ToolResult::ok(summary, structured)
}

// ---------------------------------------------------------------------------
// editorconfig_resolve
// ---------------------------------------------------------------------------

fn editorconfig_resolve() -> Tool {
    let input = format!(
        r#"{{"type":"object","properties":{{"root":{{"type":"string","description":"{ROOT_DESCRIPTION}"}},"paths":{}}},"required":["paths"],"additionalProperties":false}}"#,
        schema_paths("File paths relative to the root (they need not exist yet).")
    );
    let output = r#"{"type":"object","properties":{"results":{"type":"array","items":{"type":"object","properties":{
"path":{"type":"string"},
"properties":{"type":"object","description":"The effective properties (name: value), as an EditorConfig plugin applies them. A property not listed falls back to the editor's own default."},
"trace":{"type":"array","items":{"type":"object","properties":{"name":{"type":"string"},"value":{"type":"string"},"file":{"type":["string","null"],"description":"The .editorconfig that set it (root-relative, or absolute outside the root); null when derived."},"section":{"type":["string","null"],"description":"The [section] glob that matched."},"derived":{"type":"boolean","description":"Not written anywhere: derived by the EditorConfig rules (tab_width from indent_size, indent_size from indent_style = tab)."}},"required":["name","value","file","section","derived"],"additionalProperties":false}},
"files":{"type":"array","items":{"type":"object","properties":{"file":{"type":"string"},"root":{"type":"boolean"},"outside_root":{"type":"boolean"}},"required":["file","root","outside_root"],"additionalProperties":false},"description":"The .editorconfig files read, nearest first, up to the one with root = true."},
"root_found":{"type":"boolean","description":"A file with root = true stopped the search; otherwise every directory up to / was searched."}
},"required":["path","properties","trace","files","root_found"],"additionalProperties":false}}},"required":["results"],"additionalProperties":false}"#;
    Tool::new(
        "editorconfig_resolve",
        "Effective EditorConfig settings for a file",
        "Resolves the EditorConfig properties (indent_style, indent_size, tab_width, end_of_line, charset, trim_trailing_whitespace, insert_final_newline, max_line_length, ...) that apply to each path, exactly as the reference EditorConfig core does: every .editorconfig from the file's directory up to the one with root = true, nearer files winning, later sections winning, full glob rules (`**`, `{a,b}`, `{1..9}`). Reports the file and [section] that set each property. Call it before writing or reformatting a file so the indentation and line endings match the project, instead of guessing from neighbouring files.",
        &input,
        editorconfig_handler,
    )
    .output_schema(output)
    .read_only()
    .idempotent()
}

fn editorconfig_handler(args: &Json) -> ToolResult {
    let root = match Root::from_args(args) {
        Ok(r) => r,
        Err(e) => return tool_error(e),
    };
    let mut cache: HashMap<PathBuf, Option<String>> = HashMap::new();
    let mut results = Vec::new();
    let mut lines = Vec::new();
    for given in get_strings(args, "paths") {
        let rp: RelPath = match root.resolve(given) {
            Ok(rp) => rp,
            Err(e) => return tool_error(e),
        };
        if rp.rel.is_empty() || rp.trailing_slash {
            return tool_error(format!("{given}: give a file path; EditorConfig properties apply to files"));
        }
        let target = root.abs(&rp);
        // Every .editorconfig from the target's directory up to /.
        let mut files: Vec<ecfg::EcFile> = Vec::new();
        let mut paths: Vec<PathBuf> = Vec::new();
        let mut dir: Option<&Path> = target.parent();
        while let Some(d) = dir {
            let p = d.join(".editorconfig");
            let text = match cache.get(&p) {
                Some(t) => t.clone(),
                None => {
                    let t = match read_file(&p, true) {
                        Ok(Some(bytes)) => Some(String::from_utf8_lossy(&bytes).into_owned()),
                        Ok(None) => None,
                        Err(e) => return tool_error(format!("{}: {e}", p.display())),
                    };
                    cache.insert(p.clone(), t.clone());
                    t
                }
            };
            if let Some(text) = text {
                files.push(ecfg::EcFile { path: p.to_string_lossy().replace('\\', "/"), text });
                paths.push(p);
                // stop reading once a file says root = true: resolve_traced
                // tells, so ask it with the files so far
                let probe = ecfg::resolve_traced(&target.to_string_lossy().replace('\\', "/"), &files);
                if probe.root.is_some() {
                    break;
                }
            }
            dir = d.parent();
        }
        let r = ecfg::resolve_traced(&target.to_string_lossy().replace('\\', "/"), &files);
        let props = Json::Object(r.properties.iter().map(|(k, v)| (k.clone(), s(v))).collect());
        let trace: Vec<Json> = r
            .properties
            .iter()
            .zip(&r.origins)
            .map(|((k, v), o)| match o {
                ecfg::Origin::Section { file, section } => obj(vec![
                    ("name", s(k)),
                    ("value", s(v)),
                    ("file", s(root.display(&paths[*file]))),
                    ("section", s(section)),
                    ("derived", b(false)),
                ]),
                ecfg::Origin::Derived => {
                    obj(vec![("name", s(k)), ("value", s(v)), ("file", null()), ("section", null()), ("derived", b(true))])
                }
            })
            .collect();
        let used: Vec<Json> = r
            .used
            .iter()
            .map(|&i| {
                obj(vec![
                    ("file", s(root.display(&paths[i]))),
                    ("root", b(r.root == Some(i))),
                    ("outside_root", b(!paths[i].starts_with(&root.dir))),
                ])
            })
            .collect();
        let shown: Vec<String> = r.properties.iter().map(|(k, v)| format!("{k}={v}")).collect();
        lines.push(if shown.is_empty() {
            format!("{}: no EditorConfig properties apply", rp.rel)
        } else {
            format!("{}: {}", rp.rel, shown.join(" "))
        });
        results.push(obj(vec![
            ("path", s(&rp.rel)),
            ("properties", props),
            ("trace", arr(trace)),
            ("files", arr(used)),
            ("root_found", b(r.root.is_some())),
        ]));
    }
    ToolResult::ok(lines.join("; "), obj(vec![("results", arr(results))]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_versions() {
        assert_eq!(parse_git_version("git version 2.43.0"), Some((2, 43)));
        assert_eq!(parse_git_version("2.52.0.windows.1"), Some((2, 52)));
        assert_eq!(parse_git_version("git version 2.39.5 (Apple Git-154)"), Some((2, 39)));
        assert_eq!(parse_git_version("two"), None);
    }

    #[test]
    fn pattern_lines() {
        assert!(is_pattern_line(b"*.o"));
        assert!(!is_pattern_line(b"# c"));
        assert!(!is_pattern_line(b"   "));
        assert!(!is_pattern_line(b""));
        assert_eq!(lines_of(b"a\nb\n"), vec![&b"a"[..], b"b"]);
        assert_eq!(lines_of(b"a\nb"), vec![&b"a"[..], b"b"]);
        assert!(lines_of(b"").is_empty());
        assert_eq!(lines_of(b"\n"), vec![&b""[..]]);
    }

    #[test]
    fn quoting() {
        assert_eq!(shell_quote("src/a.rs"), "src/a.rs");
        assert_eq!(shell_quote("a b's"), r"'a b'\''s'");
    }
}
