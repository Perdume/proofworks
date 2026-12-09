//! Lockfile changes (SELECTION-2.md L4).
//!
//! - `lockfile_diff`: what a lockfile change adds, removes, upgrades and
//!   downgrades (version level, direct or transitive, duplicates) and the
//!   tampering signals a line diff hides, for a lockfile against a git
//!   revision (`git cat-file`, nothing is written), against another file, or
//!   between two texts.
//!
//! Engine: `lockdiff` (npm's Arborist `loadVirtual` ported, the package lists
//! of 262 real lockfiles equal to `npm ls --all --package-lock-only` of npm
//! 12; Cargo.lock, uv.lock, poetry.lock, pdm.lock, hash-pinned requirements,
//! go.mod and go.sum read as cargo, uv, Poetry, PDM, pip and go read them).
//! The engine owns the formats: when it learns a new one, this tool reads it
//! with no change here.

use crate::root::{Root, ROOT_DESCRIPTION};
use crate::val::{arr, b, get_bool, get_str, get_usize, n, null, obj, opt_s, s};
use lockdiff::format::FORMATS;
use lockdiff::{Change, ChangeKind, Level, Lockfile, Report, Severity, Signal, SignalKind};
use mcpserve::{Json, Tool, ToolResult};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The tools of this group, in the order clients list them.
pub fn tools() -> Vec<Tool> {
    vec![lockfile_diff()]
}

/// Largest lockfile read from disk or from git. Lockfiles of big monorepos
/// pass 4 MiB (the limit of the other tools), so this one is higher.
pub const MAX_LOCK_BYTES: u64 = 32 << 20;
/// Largest `before` / `after` text (both travel in one MCP message).
pub const MAX_TEXT_CHARS: usize = 12 << 20;
/// Changes listed when `top` is not given.
pub const DEFAULT_TOP: usize = 20;
/// Most changes `top` may ask for (0 lists all).
pub const MAX_TOP: usize = 10_000;
/// Signals and direct changes named in the summary sentence.
const SUMMARY_ITEMS: usize = 5;
/// Longest git revision argument accepted.
const MAX_REF: usize = 256;

/// Lockfile names of package managers whose format this build of the engine
/// may not read; a changed one is named in the notes instead of passing
/// silently. Names the engine reads ([`FORMATS`]) are taken out at run time.
pub const OTHER_LOCKFILES: &[&str] = &[
    "yarn.lock",
    "pnpm-lock.yaml",
    "bun.lock",
    "bun.lockb",
    "deno.lock",
    "Cargo.lock",
    "poetry.lock",
    "uv.lock",
    "pdm.lock",
    "Pipfile.lock",
    "go.sum",
    "Gemfile.lock",
    "composer.lock",
    "packages.lock.json",
    "gradle.lockfile",
    "pubspec.lock",
    "Package.resolved",
    "Podfile.lock",
    "mix.lock",
    "flake.lock",
];

fn supported_names() -> Vec<&'static str> {
    FORMATS.iter().flat_map(|f| f.file_names.iter().copied()).collect()
}

/// Whether the engine reads a file of this name (its own rule: the file
/// names of [`FORMATS`], and e.g. `requirements-dev.txt` for pip).
fn is_supported(base: &str) -> bool {
    lockdiff::detect(base, b"").is_some()
}

/// The file names the engine reads, for messages.
fn supported_label() -> String {
    let mut names = supported_names();
    if is_supported("requirements-x.txt") {
        names.retain(|n| *n != "requirements.txt");
        names.push("requirements*.txt");
    }
    if is_supported("constraints-x.txt") {
        names.push("constraints*.txt");
    }
    names.join(", ")
}

fn other_names() -> Vec<&'static str> {
    OTHER_LOCKFILES.iter().copied().filter(|n| !is_supported(n)).collect()
}

fn base_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn json_list(items: &[&str]) -> String {
    format!("[{}]", items.iter().map(|i| format!("\"{i}\"")).collect::<Vec<_>>().join(","))
}

// ---------------------------------------------------------------------------
// definition
// ---------------------------------------------------------------------------

const DESCRIPTION: &str = "Summarises a lockfile change the way the package manager reads the files (npm package-lock.json, yarn.lock, pnpm-lock.yaml, Cargo.lock, uv.lock, poetry.lock, pdm.lock, hash-pinned requirements.txt, go.mod, go.sum): which packages were added, removed, upgraded or downgraded and by which level (major, minor, patch, by each ecosystem's version rules, and whether the new version leaves the old caret range), which of them the project declares directly, duplicate versions gained or lost, and the supply-chain signals a line diff hides (the same name@version with a new hash, a download from a host the old lockfile never used or for another package, a new install script or a Python package that must now be built from source, a duplicate JSON key or go.sum line, a dependency moved to git or a fork). Call it instead of reading a lockfile diff: when reviewing a Dependabot or Renovate PR, after `npm update`, `yarn upgrade`, `pnpm update`, `cargo update`, `uv lock --upgrade` or `go get -u`, or when asked \"is this lockfile change OK\" or \"what did this update pull in\". Compares the lockfile at a git revision (default HEAD) with the working tree or with another revision, through git's object database (nothing is written); or a file with another file; or two lockfile texts. Without path it finds the lockfile that changed. A version title such as \"Bump X from A to B\" says nothing about the other packages or the signals; this tool does.";

fn lockfile_diff() -> Tool {
    let formats: Vec<&str> = FORMATS.iter().map(|f| f.name).collect();
    let formats = json_list(&formats);
    let names = supported_label();
    let input = format!(
        r#"{{"type":"object","properties":{{
"root":{{"type":"string","description":"{ROOT_DESCRIPTION}"}},
"path":{{"type":"string","minLength":1,"description":"The lockfile, relative to the root ({names}). Without path, before and after, the tool asks git which lockfile changed between base_ref and the working tree (or head_ref) and compares that one."}},
"base_ref":{{"type":"string","minLength":1,"maxLength":{MAX_REF},"description":"The git revision to compare from: a branch, tag, commit or expression such as origin/main or HEAD~3. Default HEAD (the uncommitted change). For a pull request, the base branch (origin/main) with merge_base true."}},
"head_ref":{{"type":"string","minLength":1,"maxLength":{MAX_REF},"description":"The git revision to compare to. Default: the file in the working tree."}},
"merge_base":{{"type":"boolean","description":"Compare from the merge base of base_ref and head_ref (or HEAD) instead of base_ref itself, as a pull request diff does: changes made on the base branch after the PR branched are then not shown as reverted. Default false."}},
"before_path":{{"type":"string","minLength":1,"description":"Another lockfile under the root to compare from, instead of a git revision (e.g. a saved copy). Needs path."}},
"before":{{"type":"string","maxLength":{MAX_TEXT_CHARS},"description":"The old lockfile's text, instead of files. Needs after; not with path or the git arguments."}},
"after":{{"type":"string","maxLength":{MAX_TEXT_CHARS},"description":"The new lockfile's text. Needs before."}},
"format":{{"type":"string","enum":{formats},"description":"Read both sides as this format instead of detecting it from the file name and content (needed for texts whose content does not say, such as a requirements file)."}},
"top":{{"type":"integer","minimum":0,"maximum":{MAX_TOP},"description":"List at most this many changes, most significant first (direct dependencies, downgrades, breaking and major upgrades, other changes, additions, removals, minor, patch, duplicates). Default {DEFAULT_TOP}; 0 lists all. changes_total always counts all."}}
}},"additionalProperties":false}}"#
    );
    let side = r#"{"type":"object","properties":{
"source":{"type":"string","description":"Where this side was read: REV:PATH, a file path, the working tree file, or the before / after argument."},
"ref":{"type":["string","null"],"description":"The git revision as given (merge base: base...head), or null."},
"commit":{"type":["string","null"],"description":"The commit it resolved to, or null."},
"exists":{"type":"boolean","description":"false when the lockfile does not exist on this side (a new or deleted lockfile): every package then counts as added or removed."},
"format":{"type":"string"},
"schema":{"type":"integer","description":"The format's own version, e.g. npm lockfileVersion or the Cargo.lock version."},
"label":{"type":"string","description":"e.g. npm lockfile v3, Cargo.lock v4, go.sum."},
"packages":{"type":"integer","description":"Installed package instances."},
"names":{"type":"integer","description":"Distinct package names."},
"duplicated":{"type":"integer","description":"Names with more than one version."}
},"required":["source","ref","commit","exists","format","schema","label","packages","names","duplicated"],"additionalProperties":false}"#;
    let levels = r#"["major","premajor","minor","preminor","patch","prepatch","prerelease"]"#;
    let kinds: Vec<&str> = SignalKind::ALL.iter().map(|k| k.name()).collect();
    let kinds = json_list(&kinds);
    let output = format!(
        r#"{{"type":"object","properties":{{
"path":{{"type":["string","null"],"description":"The lockfile, relative to the root; null for texts."}},
"before":{side},
"after":{side},
"identical":{{"type":"boolean","description":"The two sides are the same bytes."}},
"counts":{{"type":"object","description":"Per package name. upgraded = major + minor + patch + prerelease (premajor counts as major, and so on). breaking: upgrades outside the old version's caret range (every major, a minor of a 0.x package; Poetry's caret for Python).","properties":{{
"added":{{"type":"integer"}},"removed":{{"type":"integer"}},"upgraded":{{"type":"integer"}},"major":{{"type":"integer"}},"minor":{{"type":"integer"}},"patch":{{"type":"integer"}},"prerelease":{{"type":"integer"}},"breaking":{{"type":"integer"}},"downgraded":{{"type":"integer"}},"changed":{{"type":"integer","description":"Between versions that cannot be ordered (git commits, tarball URLs)."}}
}},"required":["added","removed","upgraded","major","minor","patch","prerelease","breaking","downgraded","changed"],"additionalProperties":false}},
"max_severity":{{"type":["string","null"],"enum":["high","medium","low",null],"description":"The most severe signal, or null when there is none."}},
"signal_counts":{{"type":"object","description":"Places per severity (a grouped signal counts 1 + more).","properties":{{"high":{{"type":"integer"}},"medium":{{"type":"integer"}},"low":{{"type":"integer"}}}},"required":["high","medium","low"],"additionalProperties":false}},
"signals":{{"type":"array","description":"Supply-chain signals new in the after side, most severe first; at most 20 per kind (the rest are counted in more).","items":{{"type":"object","properties":{{
"kind":{{"type":"string","enum":{kinds}}},
"severity":{{"type":"string","enum":["high","medium","low"]}},
"name":{{"type":"string","description":"Package name; empty for a file-level signal."}},
"version":{{"type":"string"}},
"id":{{"type":"string","description":"Where: the package's id in the lockfile (an npm location such as node_modules/a/node_modules/b, a Cargo or Python package id, a Go module) or a path inside the file."}},
"before":{{"type":["string","null"]}},
"after":{{"type":["string","null"]}},
"more":{{"type":"integer","description":"Further places with the same signal, grouped into this one."}},
"message":{{"type":"string"}},
"meaning":{{"type":"string","description":"What the signal means and what to check."}}
}},"required":["kind","severity","name","version","id","before","after","more","message","meaning"],"additionalProperties":false}}}},
"changes":{{"type":"array","description":"Per package name, most significant first; at most top entries.","items":{{"type":"object","properties":{{
"kind":{{"type":"string","enum":["added","removed","upgraded","downgraded","changed","added-version","removed-version"],"description":"added-version / removed-version: the name stays and gains or loses one of several versions (a duplicate)."}},
"name":{{"type":"string"}},
"from":{{"type":["string","null"]}},
"to":{{"type":["string","null"]}},
"level":{{"type":["string","null"],"enum":{levels_null},"description":"The step from -> to: node-semver's diff for npm and Cargo, the same rules on the release segment for PEP 440 and on Go module versions; null when either side is not a version."}},
"breaking":{{"type":"boolean","description":"An upgrade outside ^from."}},
"direct":{{"type":["string","null"],"enum":["prod","dev","optional","peer","peerOptional",null],"description":"How the root or a workspace declares the name; null for a transitive dependency (unknown when records_direct is false)."}},
"dev":{{"type":"boolean","description":"Every instance is a dev-only dependency."}},
"versions_before":{{"type":"integer"}},
"versions_after":{{"type":"integer"}}
}},"required":["kind","name","from","to","level","breaking","direct","dev","versions_before","versions_after"],"additionalProperties":false}}}},
"changes_total":{{"type":"integer"}},
"records_direct":{{"type":"boolean","description":"Whether either side records which dependencies are direct (npm lockfileVersion 1 does not)."}},
"notes":{{"type":"array","items":{{"type":"string"}},"description":"What could not be compared, new or deleted files, other lockfiles that changed, and how the revisions relate."}}
}},"required":["path","before","after","identical","counts","max_severity","signal_counts","signals","changes","changes_total","records_direct","notes"],"additionalProperties":false}}"#,
        levels_null = levels.replace(']', ",null]"),
    );
    Tool::new(
        "lockfile_diff",
        "What a lockfile change adds, upgrades and hides",
        DESCRIPTION,
        &input,
        handler,
    )
    .output_schema(&output)
    .read_only()
    .idempotent()
}

// ---------------------------------------------------------------------------
// git, read-only
// ---------------------------------------------------------------------------

/// git run in the root, for reading only: no optional locks (so even an index
/// refresh is not written), no fsmonitor hook, no prompts, no pager.
struct Git {
    dir: PathBuf,
}

struct GitOut {
    ok: bool,
    code: Option<i32>,
    stdout: Vec<u8>,
    stderr: String,
}

impl Git {
    fn run(&self, args: &[&str], stdin: Option<&[u8]>) -> Result<GitOut, String> {
        let mut child = Command::new("git")
            .args(["-c", "core.fsmonitor=false", "-c", "core.untrackedCache=false"])
            .args(args)
            .current_dir(&self.dir)
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_PAGER", "cat")
            .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| {
                if e.kind() == io::ErrorKind::NotFound {
                    "git is not installed (or not on the server's PATH); pass before_path with path, or the two lockfile texts as before and after".to_string()
                } else {
                    format!("cannot run git: {e}")
                }
            })?;
        if let Some(input) = stdin {
            let mut pipe = child.stdin.take().expect("piped stdin");
            pipe.write_all(input).map_err(|e| format!("cannot talk to git: {e}"))?;
        }
        let out = child.wait_with_output().map_err(|e| format!("cannot run git: {e}"))?;
        Ok(GitOut {
            ok: out.status.success(),
            code: out.status.code(),
            stdout: out.stdout,
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        })
    }

    /// Whether the root is in a work tree; an error when it is in no repository.
    fn has_work_tree(&self) -> Result<bool, String> {
        let out = self.run(&["rev-parse", "--is-inside-work-tree"], None)?;
        if !out.ok {
            let why = if out.stderr.is_empty() { String::new() } else { format!(" ({})", first_line(&out.stderr)) };
            return Err(format!(
                "the root {} is not in a git repository{why}; pass before_path with path, or the two lockfile texts as before and after",
                self.dir.display()
            ));
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim() == "true")
    }

    /// The commit a revision names.
    fn commit(&self, rev: &str, arg: &str) -> Result<String, String> {
        check_ref(rev, arg)?;
        let out = self.run(&["rev-parse", "--verify", "--quiet", &format!("{rev}^{{commit}}")], None)?;
        let hash = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !out.ok || hash.is_empty() {
            if rev == "HEAD" {
                return Err("the repository has no commit yet, so HEAD names nothing to compare with; commit the lockfile first, or pass before_path with path, or the two texts as before and after".into());
            }
            return Err(format!(
                "{arg} {rev:?} is not a commit in this repository (fetch it first, e.g. `git fetch origin main` for origin/main)"
            ));
        }
        Ok(hash)
    }

    fn merge_base(&self, a: &str, b: &str) -> Result<String, String> {
        let out = self.run(&["merge-base", a, b], None)?;
        let hash = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !out.ok || hash.is_empty() {
            return Err("the two revisions have no common ancestor, so there is no merge base; set merge_base false".into());
        }
        Ok(hash)
    }

    /// Whether `a` is an ancestor of `b`.
    fn is_ancestor(&self, a: &str, b: &str) -> Result<bool, String> {
        let out = self.run(&["merge-base", "--is-ancestor", a, b], None)?;
        match out.code {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err(format!("git merge-base --is-ancestor: {}", first_line(&out.stderr))),
        }
    }

    /// The file at `rel` (relative to the root) in `commit`; `None` when the
    /// commit has no such path.
    fn blob(&self, commit: &str, rel: &str, shown: &str) -> Result<Option<Vec<u8>>, String> {
        let spec = format!("{commit}:./{rel}\n");
        let out = self.run(&["cat-file", "--batch-check"], Some(spec.as_bytes()))?;
        if !out.ok {
            return Err(format!("git cat-file: {}", first_line(&out.stderr)));
        }
        let line = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let fields: Vec<&str> = line.split(' ').collect();
        if fields.last() == Some(&"missing") {
            return Ok(None);
        }
        let [oid, kind, size] = fields[..] else {
            return Err(format!("{shown}: git cannot read it ({line})"));
        };
        if kind != "blob" {
            return Err(format!("{shown} is a {kind} at that revision, not a file"));
        }
        let size: u64 = size.parse().map_err(|_| format!("{shown}: git reports size {size:?}"))?;
        if size > MAX_LOCK_BYTES {
            return Err(format!("{shown} is {size} bytes, more than the {MAX_LOCK_BYTES} bytes this tool reads"));
        }
        let out = self.run(&["cat-file", "blob", oid], None)?;
        if !out.ok {
            return Err(format!("git cat-file blob {oid}: {}", first_line(&out.stderr)));
        }
        Ok(Some(out.stdout))
    }

    /// Paths under the root (relative to it) that differ between `base` and
    /// `head` (or the working tree).
    fn changed(&self, base: &str, head: Option<&str>) -> Result<Vec<String>, String> {
        let mut args = vec!["diff", "--name-only", "-z", "--relative", "--no-renames", "--no-ext-diff", "--no-textconv", base];
        if let Some(h) = head {
            args.push(h);
        }
        args.push("--");
        let out = self.run(&args, None)?;
        if !out.ok {
            return Err(format!("git diff --name-only: {}", first_line(&out.stderr)));
        }
        Ok(out
            .stdout
            .split(|&c| c == 0)
            .filter(|p| !p.is_empty())
            .map(|p| String::from_utf8_lossy(p).into_owned())
            .collect())
    }
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or("").trim()
}

/// A revision argument git will read as a revision and never as an option.
fn check_ref(rev: &str, arg: &str) -> Result<(), String> {
    if rev.starts_with('-') {
        return Err(format!("{arg} {rev:?}: a revision cannot start with '-'"));
    }
    if rev.is_empty() || rev.len() > MAX_REF || rev.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(format!("{arg} {rev:?} is not a revision name (no spaces or control characters, at most {MAX_REF} bytes)"));
    }
    Ok(())
}

/// Read a lockfile from disk: `Ok(None)` when it does not exist.
fn read_lock_file(p: &Path, shown: &str) -> Result<Option<Vec<u8>>, String> {
    match std::fs::metadata(p) {
        Ok(m) if m.is_file() => {
            if m.len() > MAX_LOCK_BYTES {
                return Err(format!("{shown} is {} bytes, more than the {MAX_LOCK_BYTES} bytes this tool reads", m.len()));
            }
            let mut buf = Vec::new();
            std::fs::File::open(p)
                .and_then(|f| f.take(MAX_LOCK_BYTES + 1).read_to_end(&mut buf))
                .map_err(|e| format!("{shown}: {e}"))?;
            Ok(Some(buf))
        }
        Ok(_) => Err(format!("{shown} is a directory; give the lockfile itself")),
        Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => Ok(None),
        Err(e) => Err(format!("{shown}: {e}")),
    }
}

// ---------------------------------------------------------------------------
// the two sides
// ---------------------------------------------------------------------------

/// One side of the comparison before it is parsed.
struct Side {
    source: String,
    rev: Option<String>,
    commit: Option<String>,
    bytes: Option<Vec<u8>>,
}

struct Input {
    path: Option<String>,
    /// The after side is the working-tree file (git mode without head_ref).
    working_tree: bool,
    /// git mode: base_ref is not an ancestor of the compared tip.
    diverged: bool,
    /// The file name formats are detected from.
    name: String,
    before: Side,
    after: Side,
    notes: Vec<String>,
}

fn text_side(source: &str, text: &str) -> Side {
    Side { source: source.into(), rev: None, commit: None, bytes: Some(text.as_bytes().to_vec()) }
}

fn file_side(root: &Root, arg: &str, value: &str) -> Result<(String, Side), String> {
    let rp = root.resolve(value)?;
    if rp.rel.is_empty() || rp.trailing_slash {
        return Err(format!("{arg} {value}: give the lockfile, not a directory"));
    }
    let bytes = read_lock_file(&root.abs(&rp), &rp.rel)?;
    Ok((rp.rel.clone(), Side { source: rp.rel, rev: None, commit: None, bytes }))
}

const GIT_ONLY: [&str; 3] = ["base_ref", "head_ref", "merge_base"];

fn gather(args: &Json) -> Result<Input, String> {
    let before_text = get_str(args, "before");
    let after_text = get_str(args, "after");
    let path = get_str(args, "path");
    let before_path = get_str(args, "before_path");
    let git_args: Vec<&str> = GIT_ONLY.iter().copied().filter(|k| crate::val::get(args, k).is_some()).collect();

    // two texts
    if before_text.is_some() || after_text.is_some() {
        let (Some(bt), Some(at)) = (before_text, after_text) else {
            return Err("give both before and after (the two lockfile texts), or neither".into());
        };
        let mut extra: Vec<&str> = git_args.clone();
        if path.is_some() {
            extra.push("path");
        }
        if before_path.is_some() {
            extra.push("before_path");
        }
        if !extra.is_empty() {
            return Err(format!(
                "before and after are the two lockfile texts; do not combine them with {}",
                extra.join(", ")
            ));
        }
        return Ok(Input {
            path: None,
            working_tree: false,
            diverged: false,
            name: String::new(),
            before: text_side("before", bt),
            after: text_side("after", at),
            notes: Vec::new(),
        });
    }

    let root = Root::from_args(args)?;

    // two files
    if let Some(bp) = before_path {
        let Some(p) = path else {
            return Err("before_path needs path (the lockfile to compare it with)".into());
        };
        if !git_args.is_empty() {
            return Err(format!(
                "before_path compares two files; do not combine it with {}",
                git_args.join(", ")
            ));
        }
        let (rel_b, before) = file_side(&root, "before_path", bp)?;
        let (rel, after) = file_side(&root, "path", p)?;
        if before.bytes.is_none() {
            return Err(format!("before_path {rel_b}: no such file under {}", root.dir.display()));
        }
        if after.bytes.is_none() {
            return Err(format!("path {rel}: no such file under {}", root.dir.display()));
        }
        return Ok(Input {
            name: rel.clone(),
            path: Some(rel),
            working_tree: false,
            diverged: false,
            before,
            after,
            notes: Vec::new(),
        });
    }

    // git
    let git = Git { dir: root.dir.clone() };
    let base_ref = get_str(args, "base_ref").unwrap_or("HEAD");
    let head_ref = get_str(args, "head_ref");
    let merge_base = get_bool(args, "merge_base").unwrap_or(false);
    let work_tree = git.has_work_tree()?;
    if head_ref.is_none() && !work_tree {
        return Err(format!(
            "{} is not in a git work tree, so there is no working-tree file; give head_ref",
            root.dir.display()
        ));
    }
    let base_commit = git.commit(base_ref, "base_ref")?;
    let head_commit = match head_ref {
        Some(h) => Some(git.commit(h, "head_ref")?),
        None => None,
    };
    let mut notes = Vec::new();
    let mut diverged = false;
    let tip_name = head_ref.unwrap_or("HEAD");
    let (from_rev, from_commit) = if merge_base {
        let tip = match &head_commit {
            Some(c) => c.clone(),
            None => git.commit("HEAD", "HEAD")?,
        };
        let mb = git.merge_base(&base_commit, &tip)?;
        (format!("{base_ref}...{tip_name}"), mb)
    } else {
        if base_ref != "HEAD" || head_ref.is_some() {
            let tip = match &head_commit {
                Some(c) => Some(c.clone()),
                None => git.commit("HEAD", "HEAD").ok(),
            };
            if let Some(tip) = tip {
                if base_commit != tip && !git.is_ancestor(&base_commit, &tip)? {
                    diverged = true;
                    notes.push(format!(
                        "{base_ref} is not an ancestor of {tip_name}: changes made on {base_ref} since {tip_name} branched from it show here as reverted; merge_base: true compares from the branch point, as a pull request diff does"
                    ));
                }
            }
        }
        (base_ref.to_string(), base_commit.clone())
    };

    let rel = match path {
        Some(p) => {
            let rp = root.resolve(p)?;
            if rp.rel.is_empty() || rp.trailing_slash {
                return Err(format!("path {p}: give the lockfile, not a directory"));
            }
            if rp.rel.contains('\n') {
                return Err(format!("path {p:?}: a lockfile path cannot contain a line break"));
            }
            rp.rel
        }
        None => {
            let after_name = head_ref.map_or("the working tree".to_string(), |h| h.to_string());
            find_changed(&git, &from_commit, head_commit.as_deref(), &from_rev, &after_name, &mut notes).map_err(|e| {
                if get_str(args, "base_ref").is_none() && head_ref.is_none() {
                    format!("{e}. Without base_ref the tool looks only at uncommitted changes; to review a pull request or other commits, pass base_ref (e.g. origin/main) and merge_base true")
                } else {
                    e
                }
            })?
        }
    };

    let before_bytes = git.blob(&from_commit, &rel, &format!("{from_rev}:{rel}"))?;
    let after = match (&head_ref, &head_commit) {
        (Some(h), Some(c)) => Side {
            source: format!("{h}:{rel}"),
            rev: Some(h.to_string()),
            commit: Some(c.clone()),
            bytes: git.blob(c, &rel, &format!("{h}:{rel}"))?,
        },
        _ => {
            let rp = root.resolve(&rel)?;
            Side { source: rel.clone(), rev: None, commit: None, bytes: read_lock_file(&root.abs(&rp), &rel)? }
        }
    };
    let before = Side {
        source: format!("{from_rev}:{rel}"),
        rev: Some(from_rev.clone()),
        commit: Some(from_commit),
        bytes: before_bytes,
    };
    if before.bytes.is_none() && after.bytes.is_none() {
        let where_after = head_ref.map_or("in the working tree".to_string(), |h| format!("at {h}"));
        return Err(format!("{rel} exists neither at {from_rev} nor {where_after}"));
    }
    Ok(Input { name: rel.clone(), path: Some(rel), working_tree: head_ref.is_none(), diverged, before, after, notes })
}

/// The one supported lockfile that changed; other lockfiles that changed go to `notes`.
fn find_changed(
    git: &Git,
    from: &str,
    head: Option<&str>,
    from_name: &str,
    to_name: &str,
    notes: &mut Vec<String>,
) -> Result<String, String> {
    let others = other_names();
    let mut found = Vec::new();
    let mut unread = Vec::new();
    for p in git.changed(from, head)? {
        let name = base_name(&p);
        // vendored node_modules hold other packages' files; only npm's hidden lockfile counts there
        let in_node_modules = p.split('/').any(|c| c == "node_modules");
        if in_node_modules && name != ".package-lock.json" {
            continue;
        }
        if is_supported(name) {
            found.push(p);
        } else if others.contains(&name) {
            unread.push(p);
        }
    }
    let unread_note = |list: &[String]| {
        format!(
            "also changed, in a format this build does not read: {} (review {} with the package manager's own tools)",
            list.join(", "),
            if list.len() == 1 { "it" } else { "them" }
        )
    };
    match found.len() {
        1 => {
            if !unread.is_empty() {
                notes.push(unread_note(&unread));
            }
            Ok(found.pop().expect("one"))
        }
        0 if unread.is_empty() => Err(format!(
            "no lockfile changed between {from_name} and {to_name} (looked for {} under the root); pass path to compare a file anyway",
            supported_label()
        )),
        0 => Err(format!(
            "between {from_name} and {to_name} only {} changed, and this build reads {}; review {} with the package manager's own tools",
            unread.join(", "),
            supported_label(),
            if unread.len() == 1 { "it" } else { "them" }
        )),
        _ => Err(format!(
            "{} lockfiles changed between {from_name} and {to_name}: {}; pass path to compare one (call once per lockfile)",
            found.len(),
            found.join(", ")
        )),
    }
}

// ---------------------------------------------------------------------------
// the report
// ---------------------------------------------------------------------------

fn parse_side(name: &str, side: &Side, format: Option<lockdiff::Format>) -> Result<Option<Lockfile>, String> {
    let Some(bytes) = &side.bytes else { return Ok(None) };
    let format = match format {
        Some(f) => f,
        None => match lockdiff::detect(name, bytes) {
            Some(f) => f,
            None if bytes.starts_with(b"<<<<<<<") => {
                return Err(format!(
                    "{}: the lockfile has merge-conflict markers; regenerate it with the package manager (e.g. `npm install --package-lock-only`) instead of picking hunks, then compare",
                    side.source
                ));
            }
            None if name.is_empty() => {
                let names: Vec<&str> = FORMATS.iter().map(|f| f.name).collect();
                return Err(format!(
                    "{}: cannot tell the lockfile format from the text; pass format ({})",
                    side.source,
                    names.join(", ")
                ));
            }
            None => {
                return Err(format!(
                    "{}: this build does not read this lockfile format (it reads {})",
                    side.source,
                    supported_label()
                ));
            }
        },
    };
    lockdiff::parse(format, bytes).map(Some).map_err(|e| format!("{}: {e}", side.source))
}

fn empty_like(other: &Lockfile) -> Lockfile {
    Lockfile {
        format: other.format,
        schema: other.schema,
        packages: Vec::new(),
        declared: Vec::new(),
        records_direct: other.records_direct,
        records_install_scripts: other.records_install_scripts,
        hazards: Vec::new(),
        notes: Vec::new(),
    }
}

fn level_name(l: Level) -> &'static str {
    l.name()
}

fn side_json(side: &Side, lock: &Lockfile, packages: usize, names: usize, duplicated: usize) -> Json {
    obj(vec![
        ("source", s(&side.source)),
        ("ref", opt_s(side.rev.clone())),
        ("commit", opt_s(side.commit.clone())),
        ("exists", b(side.bytes.is_some())),
        ("format", s(lock.format.name())),
        ("schema", n(lock.schema as usize)),
        ("label", s(lock.format.label(lock.schema))),
        ("packages", n(packages)),
        ("names", n(names)),
        ("duplicated", n(duplicated)),
    ])
}

fn signal_json(sig: &Signal) -> Json {
    obj(vec![
        ("kind", s(sig.kind.name())),
        ("severity", s(sig.severity().name())),
        ("name", s(&sig.name)),
        ("version", s(&sig.version)),
        ("id", s(&sig.id)),
        ("before", opt_s(sig.before.clone())),
        ("after", opt_s(sig.after.clone())),
        ("more", n(sig.more)),
        ("message", s(lockdiff::render::signal_message(sig))),
        ("meaning", s(sig.kind.explain())),
    ])
}

fn change_json(c: &Change) -> Json {
    obj(vec![
        ("kind", s(c.kind.name())),
        ("name", s(&c.name)),
        ("from", opt_s(c.from.clone())),
        ("to", opt_s(c.to.clone())),
        ("level", c.level.map_or(null(), |l| s(level_name(l)))),
        ("breaking", b(c.breaking)),
        ("direct", c.direct.map_or(null(), |k| s(k.name()))),
        ("dev", b(c.dev)),
        ("versions_before", n(c.versions_before)),
        ("versions_after", n(c.versions_after)),
    ])
}

fn shown_version(v: &str) -> &str {
    if v.is_empty() { "(no version)" } else { v }
}

/// `express 4.22.3 -> 5.3.0 (major)` for the summary.
fn change_phrase(c: &Change) -> String {
    let what = match c.kind {
        ChangeKind::Upgraded => c.level.map_or("upgraded", level_name).to_string(),
        ChangeKind::Downgraded => format!("downgrade{}", c.level.map_or(String::new(), |l| format!(", {}", l.name()))),
        other => other.name().to_string(),
    };
    match (&c.from, &c.to) {
        (Some(f), Some(t)) => format!("{} {} -> {} ({what})", c.name, shown_version(f), shown_version(t)),
        (Some(v), None) | (None, Some(v)) => format!("{} {} ({what})", c.name, shown_version(v)),
        (None, None) => format!("{} ({what})", c.name),
    }
}

/// `integrity-changed ms@2.1.3` (with the host for a new host).
fn signal_phrase(sig: &Signal) -> String {
    let subject = match (sig.name.is_empty(), sig.version.is_empty()) {
        (true, _) => sig.id.clone(),
        (false, true) => sig.name.clone(),
        (false, false) => format!("{}@{}", sig.name, sig.version),
    };
    let mut out = format!("{} {subject}", sig.kind.name());
    if matches!(sig.kind, SignalKind::NewHost | SignalKind::InsecureUrl) {
        if let Some(a) = &sig.after {
            out.push_str(&format!(" ({a})"));
        }
    }
    if sig.more > 0 {
        out.push_str(&format!(" and {} more", sig.more));
    }
    out
}

/// The counts in words, as the `lockdiff` command line prints them.
fn counts_phrase(r: &Report) -> String {
    let c = &r.counts;
    let upgraded = c.major + c.minor + c.patch + c.prerelease;
    let mut parts = Vec::new();
    for (k, name) in [(c.major, "major"), (c.minor, "minor"), (c.patch, "patch"), (c.prerelease, "prerelease")] {
        if k > 0 {
            parts.push(format!("{k} {name}"));
        }
    }
    let mut up = format!("{upgraded} upgraded");
    if !parts.is_empty() {
        up.push_str(&format!(" ({}", parts.join(", ")));
        if c.breaking > 0 {
            up.push_str(&format!("; {} outside the old caret range", c.breaking));
        }
        up.push(')');
    }
    let mut out = format!("{} added, {} removed, {up}, {} downgraded", c.added, c.removed, c.downgraded);
    if c.changed > 0 {
        out.push_str(&format!(", {} changed", c.changed));
    }
    out
}

fn handler(args: &Json) -> ToolResult {
    match run(args) {
        Ok(r) => r,
        Err(e) => ToolResult::error(e),
    }
}

fn run(args: &Json) -> Result<ToolResult, String> {
    let format = match get_str(args, "format") {
        Some(name) => Some(lockdiff::Format::from_name(name).ok_or_else(|| format!("unknown format {name:?}"))?),
        None => None,
    };
    let top = get_usize(args, "top").unwrap_or(DEFAULT_TOP);
    let Input { path, working_tree, diverged, name, before, after, mut notes } = gather(args)?;

    let old = parse_side(&name, &before, format)?;
    let new = parse_side(&name, &after, format)?;
    let (old_lock, new_lock) = match (old, new) {
        (Some(o), Some(n)) => (o, n),
        (None, Some(n)) => {
            notes.insert(0, format!("{} does not exist: the lockfile is new, every package counts as added", before.source));
            (empty_like(&n), n)
        }
        (Some(o), None) => {
            notes.insert(0, format!("{} does not exist: the lockfile is deleted, every package counts as removed", after.source));
            let e = empty_like(&o);
            (o, e)
        }
        (None, None) => return Err("neither side has a lockfile".into()),
    };
    let report = lockdiff::diff(&old_lock, &new_lock);
    notes.extend(report.notes.iter().cloned());
    let identical = before.bytes.is_some() && before.bytes == after.bytes;

    let c = &report.counts;
    let listed = if top == 0 { report.changes.len() } else { top.min(report.changes.len()) };
    let count_sev = |sev: Severity| report.signals.iter().filter(|x| x.severity() == sev).map(|x| 1 + x.more).sum::<usize>();
    let (high, medium, low) = (count_sev(Severity::High), count_sev(Severity::Medium), count_sev(Severity::Low));

    // the sentence the model reads first
    let label_b = old_lock.format.label(old_lock.schema);
    let label_a = new_lock.format.label(new_lock.schema);
    let label = if label_b == label_a { label_a.clone() } else { format!("{label_b} -> {label_a}") };
    let before_shown = before.rev.as_deref().unwrap_or(&before.source);
    let after_shown = match (&after.rev, working_tree) {
        (Some(r), _) => r.as_str(),
        (None, true) => "the working tree",
        (None, false) => after.source.as_str(),
    };
    let mut summary = match &path {
        Some(p) => format!("{p}, {before_shown} -> {after_shown}: "),
        None => String::new(),
    };
    if identical {
        summary.push_str(&format!("{label}, identical bytes on both sides: nothing changed."));
    } else {
        summary.push_str(&format!(
            "{label}, {} -> {} packages; {}; names with several versions {} -> {}.",
            c.packages_before,
            c.packages_after,
            counts_phrase(&report),
            c.duplicated_before,
            c.duplicated_after
        ));
        let direct: Vec<&Change> = report.changes.iter().filter(|ch| ch.direct.is_some()).collect();
        if !direct.is_empty() {
            let shown: Vec<String> = direct.iter().take(SUMMARY_ITEMS).map(|ch| change_phrase(ch)).collect();
            let more = direct.len().saturating_sub(SUMMARY_ITEMS);
            summary.push_str(&format!(
                " Direct: {}{}.",
                shown.join(", "),
                if more > 0 { format!(" and {more} more") } else { String::new() }
            ));
        }
        if report.signals.is_empty() {
            summary.push_str(" Signals: none.");
        } else {
            let shown: Vec<String> = report.signals.iter().take(SUMMARY_ITEMS).map(signal_phrase).collect();
            let more = report.signals.len().saturating_sub(SUMMARY_ITEMS);
            summary.push_str(&format!(
                " Signals: {high} high, {medium} medium, {low} low ({}{}){}",
                shown.join("; "),
                if more > 0 { format!("; {more} more kinds or places") } else { String::new() },
                if high > 0 { "; do not merge until each high signal is explained." } else { "." }
            ));
        }
    }
    if diverged {
        summary.push_str(" Note: the base is not an ancestor of the compared tip; see notes.");
    }

    let structured = obj(vec![
        ("path", opt_s(path.clone())),
        ("before", side_json(&before, &old_lock, c.packages_before, c.names_before, c.duplicated_before)),
        ("after", side_json(&after, &new_lock, c.packages_after, c.names_after, c.duplicated_after)),
        ("identical", b(identical)),
        (
            "counts",
            obj(vec![
                ("added", n(c.added)),
                ("removed", n(c.removed)),
                ("upgraded", n(c.major + c.minor + c.patch + c.prerelease)),
                ("major", n(c.major)),
                ("minor", n(c.minor)),
                ("patch", n(c.patch)),
                ("prerelease", n(c.prerelease)),
                ("breaking", n(c.breaking)),
                ("downgraded", n(c.downgraded)),
                ("changed", n(c.changed)),
            ]),
        ),
        ("max_severity", report.max_severity().map_or(null(), |x| s(x.name()))),
        ("signal_counts", obj(vec![("high", n(high)), ("medium", n(medium)), ("low", n(low))])),
        ("signals", arr(report.signals.iter().map(signal_json).collect())),
        ("changes", arr(report.changes[..listed].iter().map(change_json).collect())),
        ("changes_total", n(report.changes.len())),
        ("records_direct", b(report.records_direct)),
        ("notes", arr(notes.into_iter().map(s).collect())),
    ]);
    Ok(ToolResult::ok(summary, structured))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refs_are_never_options() {
        assert!(check_ref("--output=/tmp/x", "base_ref").unwrap_err().contains("cannot start with '-'"));
        assert!(check_ref("-p", "base_ref").is_err());
        assert!(check_ref("a b", "base_ref").is_err());
        assert!(check_ref("a\nb", "base_ref").is_err());
        assert!(check_ref(&"x".repeat(MAX_REF + 1), "base_ref").is_err());
        for ok in ["HEAD", "origin/main", "HEAD~3", "v1.2.3", "a1b2c3d", "main@{1}", "HEAD^"] {
            assert!(check_ref(ok, "base_ref").is_ok(), "{ok}");
        }
    }

    #[test]
    fn other_lockfiles_exclude_the_ones_read() {
        assert!(is_supported("package-lock.json"));
        assert!(!is_supported("package.json"));
        for o in other_names() {
            assert!(!is_supported(o), "{o}");
        }
        assert!(supported_label().contains("package-lock.json"));
    }
}
