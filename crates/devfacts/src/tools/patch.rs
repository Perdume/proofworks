//! Patch tools (engine: `patchguard`).
//!
//! * `patch_apply` applies a unified diff only if every hunk's context matches
//!   exactly one place in its file, under `git apply`'s own matching rules. It
//!   is all-or-nothing across files: one refused hunk, one missing file, or one
//!   path outside `root`, and nothing is written. Whenever it writes, `git apply`
//!   would have written the same bytes (patchguard theorem 1), so the answer is
//!   never "it applied, but to the wrong copy".
//! * `diff_unique` writes a unified diff whose hunks each match exactly one
//!   place in the original (`patchguard diff`, byte for byte).
//!
//! The file-name rules (which side of a traditional patch to read, renames,
//! copies, creations, deletions) are those of `patchguard apply`. On top of
//! them this module confines every path to `root`: no absolute paths, no `..`,
//! nothing under `.git`, and no symbolic link anywhere on the way to a file.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use crate::root::Root;
use mcpserve::json::{self, arr, b, n, null, obj, s};
use mcpserve::{Json, Tool, ToolResult};
use patchguard::{
    ApplyError, ApplyOptions, DiffOptions, FilePatch, Hunk, HunkError, Patch, Selection,
    apply_file, apply_hunks, check_hunks, diff_hunks, match_counts, parse, unified_diff,
};

/// Largest patch text `patch_apply` accepts, in bytes.
pub const MAX_PATCH_BYTES: usize = 4 << 20;
/// Largest file either tool reads, in bytes.
pub const MAX_FILE_BYTES: u64 = 16 << 20;
/// Largest `old_content`/`new_content` `diff_unique` accepts, in bytes.
pub const MAX_CONTENT_BYTES: usize = 16 << 20;
/// Most file patches in one `patch_apply` call.
pub const MAX_FILE_PATCHES: usize = 4096;
/// Longest line text quoted back in a diagnostic, in bytes.
const QUOTE_BYTES: usize = 240;

/// The patch tools, in listing order.
pub fn tools() -> Vec<Tool> {
    vec![patch_apply(), diff_unique()]
}

// ---------------------------------------------------------------------------
// patch_apply

const APPLY_DESCRIPTION: &str = "\
Apply a unified diff (as printed by `git diff`, `git format-patch` or `diff -u`) to files under root, \
but only if every hunk's context matches exactly one place in its file, using git apply's own matching rules. \
Use this instead of editing files by hand from a diff, or running `git apply` / `patch`: those take the match \
nearest to the line number in the @@ header, so when the context also occurs elsewhere (repeated blocks, \
tests, configs, boilerplate) they silently change the wrong copy. \
All or nothing: if any hunk matches several places or none, or any file is missing, nothing is written, and \
the result lists for each hunk the line it matched, or every candidate line plus the one git apply would have \
picked, or the closest partial match with the expected and found line. Set dry_run to check without writing. \
Whenever this tool writes, `git apply` would have produced the same bytes. strip defaults to 1 when the names \
start with a/ and b/, else 0. Paths outside root, under .git, or through a symbolic link are refused. \
To make a patch that is guaranteed to match one place, use diff_unique.";

const APPLY_INPUT: &str = r#"{
  "type": "object",
  "properties": {
    "root": {"type": "string", "description": "Directory the patch paths are relative to. Default: $CLAUDE_PROJECT_DIR, else the server's working directory."},
    "patch": {"type": "string", "minLength": 1, "maxLength": 4194304, "description": "Unified diff text, git or traditional format, one or more files."},
    "strip": {"type": "integer", "minimum": 0, "maximum": 64, "description": "Leading path components to remove from names (like -p). Default: 1 if every name starts with a/ or b/, else 0."},
    "dry_run": {"type": "boolean", "description": "Check only; write nothing. Default false."}
  },
  "required": ["patch"],
  "additionalProperties": false
}"#;

const APPLY_OUTPUT: &str = r#"{
  "type": "object",
  "properties": {
    "ok": {"type": "boolean", "description": "Every hunk of every file matched exactly one place and no file had an error."},
    "written": {"type": "boolean", "description": "Files on disk were changed."},
    "dry_run": {"type": "boolean"},
    "root": {"type": "string"},
    "strip": {"type": "integer", "minimum": 0},
    "files_total": {"type": "integer", "minimum": 0},
    "hunks_total": {"type": "integer", "minimum": 0},
    "hunks_refused": {"type": "integer", "minimum": 0},
    "files": {
      "type": "array",
      "items": {
        "type": "object",
        "properties": {
          "path": {"type": "string", "description": "File written (or deleted), relative to root."},
          "old_path": {"type": "string", "description": "Source of a rename or copy."},
          "action": {"enum": ["modify", "create", "delete", "rename", "copy"]},
          "status": {"enum": ["ok", "refused", "error"]},
          "error": {"type": "string"},
          "mode": {"type": "string", "description": "New git file mode, e.g. 100755."},
          "hunks": {
            "type": "array",
            "items": {
              "type": "object",
              "properties": {
                "index": {"type": "integer", "minimum": 1},
                "header": {"type": "string"},
                "patch_line": {"type": "integer", "minimum": 1},
                "status": {"enum": ["ok", "ambiguous", "not_found"]},
                "line": {"type": ["integer", "null"], "minimum": 1, "description": "ok: 1-based line in the file as it was where the hunk matched."},
                "candidates": {"type": "array", "items": {"type": "integer", "minimum": 1}},
                "git_would_pick": {"type": "integer", "minimum": 1},
                "closest": {
                  "type": ["object", "null"],
                  "properties": {
                    "line": {"type": "integer", "minimum": 1},
                    "matching": {"type": "integer", "minimum": 0},
                    "of": {"type": "integer", "minimum": 1},
                    "first_difference": {"type": "integer", "minimum": 1},
                    "expected": {"type": ["string", "null"]},
                    "found": {"type": ["string", "null"]}
                  },
                  "required": ["line", "matching", "of", "first_difference", "expected", "found"],
                  "additionalProperties": false
                },
                "hint": {"type": "string"}
              },
              "required": ["index", "header", "patch_line", "status"],
              "additionalProperties": false
            }
          }
        },
        "required": ["path", "action", "status", "hunks"],
        "additionalProperties": false
      }
    },
    "next_steps": {"type": "array", "items": {"type": "string"}}
  },
  "required": ["ok", "written", "dry_run", "root", "strip", "files_total", "hunks_total", "hunks_refused", "files", "next_steps"],
  "additionalProperties": false
}"#;

fn patch_apply() -> Tool {
    Tool::new(
        "patch_apply",
        "Apply a patch only where it matches exactly one place",
        APPLY_DESCRIPTION,
        APPLY_INPUT,
        apply_tool,
    )
    .output_schema(APPLY_OUTPUT)
    .destructive()
}

fn apply_tool(args: &Json) -> ToolResult {
    let text = json::get(args, "patch")
        .and_then(json::as_str)
        .unwrap_or("");
    if text.len() > MAX_PATCH_BYTES {
        return ToolResult::error(format!(
            "patch is {} bytes; the limit is {MAX_PATCH_BYTES}. Split it into several calls, one or a few files each.",
            text.len()
        ));
    }
    let root = match root_dir(args) {
        Ok(r) => r,
        Err(e) => return ToolResult::error(e),
    };
    let patch = match parse(text.as_bytes()) {
        Ok(p) => p,
        Err(e) => {
            return ToolResult::error(format!(
                "the patch is not a valid unified diff: {e}. Send the diff exactly as `git diff` or `diff -u` prints it: `--- a/<path>` and `+++ b/<path>` lines, then `@@ -old,count +new,count @@` hunks whose line counts match their bodies (every context line starts with a space)."
            ));
        }
    };
    if patch.files.is_empty() {
        return ToolResult::error(
            "no file patch found: the text has no `--- `/`+++ ` header followed by an `@@` hunk (or a `diff --git` header). Send unified diff text, not a description of the change.",
        );
    }
    if patch.files.len() > MAX_FILE_PATCHES {
        return ToolResult::error(format!(
            "the patch changes {} files; the limit is {MAX_FILE_PATCHES} per call. Split it.",
            patch.files.len()
        ));
    }
    let strip = match json::get(args, "strip").and_then(json::as_u64) {
        Some(v) => v as usize,
        None => auto_strip(&patch),
    };
    let dry_run = json::get(args, "dry_run")
        .and_then(json::as_bool)
        .unwrap_or(false);
    let plan = plan(&root, &patch, strip);
    let ok = plan.refused == 0 && plan.errors == 0;
    let mut written = false;
    if ok && !dry_run {
        if let Err(e) = commit(&root, &plan) {
            return ToolResult::error(e);
        }
        written = true;
    }
    let nfiles = plan.files.len();
    let summary = summarize(&plan, ok, dry_run);
    let next = next_steps(&plan, ok, dry_run);
    let structured = obj(vec![
        ("ok", b(ok)),
        ("written", b(written)),
        ("dry_run", b(dry_run)),
        ("root", s(root.display().to_string())),
        ("strip", n(strip as u64)),
        ("files_total", n(nfiles as u64)),
        ("hunks_total", n(plan.hunks as u64)),
        ("hunks_refused", n(plan.refused as u64)),
        (
            "files",
            arr(plan.files.iter().map(FileReport::to_json).collect()),
        ),
        ("next_steps", arr(next.into_iter().map(s).collect())),
    ]);
    ToolResult::ok(summary, structured)
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The sentence the model reads first: what was written, or the first
/// reasons nothing was (with the candidate lines, so a reader of the summary
/// alone cannot mistake a refusal for a success).
fn summarize(plan: &Plan, ok: bool, dry_run: bool) -> String {
    const SHOWN: usize = 3;
    let hunks = plural(plan.hunks, "hunk", "hunks");
    let files = plural(plan.files.len(), "file", "files");
    let num = |h: &Json, k: &str| json::get(h, k).and_then(json::as_u64).unwrap_or(0);
    if ok {
        let mut lines: Vec<String> = Vec::new();
        for f in &plan.files {
            for h in &f.hunks {
                lines.push(format!("{} line {}", f.path, num(h, "line")));
            }
        }
        let at = if !lines.is_empty() && lines.len() <= SHOWN {
            format!(" ({})", lines.join(", "))
        } else {
            String::new()
        };
        return if dry_run {
            format!(
                "Dry run: {hunks} would apply to {files}{at}, each at exactly one place; nothing was written."
            )
        } else {
            format!("Applied {hunks} to {files}{at}; every hunk matched exactly one place.")
        };
    }
    let mut issues: Vec<String> = Vec::new();
    for f in &plan.files {
        if let Some(e) = &f.error {
            let first = e.split(". ").next().unwrap_or(e).trim_end_matches('.');
            issues.push(if first.starts_with(&f.path) {
                first.to_string()
            } else {
                format!("{}: {first}", f.path)
            });
        }
        for h in &f.hunks {
            let st = json::get(h, "status").and_then(json::as_str).unwrap_or("");
            let idx = num(h, "index");
            match st {
                "ambiguous" => {
                    let c: Vec<String> = json::get(h, "candidates")
                        .and_then(json::as_array)
                        .unwrap_or(&[])
                        .iter()
                        .filter_map(json::as_u64)
                        .map(|l| l.to_string())
                        .collect();
                    issues.push(format!(
                        "{} hunk {idx} matches {} places (lines {}); git apply would silently use line {}",
                        f.path,
                        c.len(),
                        c.join(", "),
                        num(h, "git_would_pick")
                    ));
                }
                "not_found" => match json::get(h, "closest").filter(|c| **c != null()) {
                    Some(c) => issues.push(format!(
                        "{} hunk {idx} matches nowhere (closest: line {}, {} of {} lines match)",
                        f.path,
                        num(c, "line"),
                        num(c, "matching"),
                        num(c, "of")
                    )),
                    None => issues.push(format!("{} hunk {idx} matches nowhere", f.path)),
                },
                _ => {}
            }
        }
    }
    let more = issues.len().saturating_sub(SHOWN);
    issues.truncate(SHOWN);
    let mut s = format!("Refused, nothing was written: {}", issues.join("; "));
    if more > 0 {
        s.push_str(&format!("; and {more} more"));
    }
    s.push('.');
    s
}

/// git's default `-p1` when the names carry its `a/` and `b/` prefixes;
/// otherwise the names are taken as they are (`diff -u` of two paths).
fn auto_strip(p: &Patch<'_>) -> usize {
    for fp in &p.files {
        for name in [&fp.old_name, &fp.new_name].into_iter().flatten() {
            if name.prefixed && !(name.path.starts_with(b"a/") || name.path.starts_with(b"b/")) {
                return 0;
            }
        }
    }
    1
}

struct FileReport {
    path: String,
    old_path: Option<String>,
    action: &'static str,
    status: &'static str,
    error: Option<String>,
    mode: Option<u32>,
    hunks: Vec<Json>,
}

impl FileReport {
    fn to_json(&self) -> Json {
        let mut v = vec![("path", s(self.path.clone()))];
        if let Some(o) = &self.old_path {
            v.push(("old_path", s(o.clone())));
        }
        v.push(("action", s(self.action)));
        v.push(("status", s(self.status)));
        if let Some(e) = &self.error {
            v.push(("error", s(e.clone())));
        }
        if let Some(m) = self.mode {
            v.push(("mode", s(format!("{m:o}"))));
        }
        v.push(("hunks", arr(self.hunks.clone())));
        obj(v)
    }
}

struct Plan {
    files: Vec<FileReport>,
    /// Final content per path (`None`: delete), in path order.
    staged: BTreeMap<PathBuf, Option<Vec<u8>>>,
    /// Git mode to give a written file.
    modes: BTreeMap<PathBuf, u32>,
    /// File on disk whose permissions a written file inherits when it has no mode.
    perm_src: BTreeMap<PathBuf, PathBuf>,
    hunks: usize,
    refused: usize,
    errors: usize,
    ambiguous: usize,
    not_found: usize,
}

/// The paths a file patch reads and writes (`patchguard apply`'s rules).
struct Target {
    read: Option<PathBuf>,
    write: Option<PathBuf>,
    remove: Option<PathBuf>,
}

fn plan(root: &Path, patch: &Patch<'_>, strip: usize) -> Plan {
    let opts = ApplyOptions {
        selection: Selection::Unique,
        unidiff_zero: false,
    };
    let mut p = Plan {
        files: Vec::new(),
        staged: BTreeMap::new(),
        modes: BTreeMap::new(),
        perm_src: BTreeMap::new(),
        hunks: 0,
        refused: 0,
        errors: 0,
        ambiguous: 0,
        not_found: 0,
    };
    for fp in &patch.files {
        p.hunks += fp.hunks.len();
        let action = if fp.is_new {
            "create"
        } else if fp.is_delete {
            "delete"
        } else if fp.is_rename {
            "rename"
        } else if fp.is_copy {
            "copy"
        } else {
            "modify"
        };
        let mut rep = FileReport {
            path: display_name(fp, strip),
            old_path: None,
            action,
            status: "ok",
            error: None,
            mode: fp.new_mode,
            hunks: Vec::new(),
        };
        match file_step(root, fp, strip, &opts, &mut p, &mut rep) {
            Ok(()) => {}
            Err(e) => {
                rep.status = "error";
                rep.error = Some(e);
                p.errors += 1;
            }
        }
        p.files.push(rep);
    }
    p
}

/// Check one file patch against the tree as already staged; stage its result.
fn file_step(
    root: &Path,
    fp: &FilePatch<'_>,
    strip: usize,
    opts: &ApplyOptions,
    p: &mut Plan,
    rep: &mut FileReport,
) -> Result<(), String> {
    if fp.is_binary {
        return Err(String::from(
            "binary patch: only text hunks are supported. Ask for a text diff, or copy the file instead.",
        ));
    }
    let t = target(fp, strip, root, &p.staged)?;
    for q in [&t.read, &t.write, &t.remove].into_iter().flatten() {
        check_path(root, q)?;
    }
    if let Some(w) = &t.write {
        rep.path = slash(w);
    } else if let Some(r) = &t.read {
        rep.path = slash(r);
    }
    if (fp.is_rename || fp.is_copy) && t.read.is_some() {
        rep.old_path = t.read.as_ref().map(|r| slash(r));
    }
    let old = match &t.read {
        Some(r) => match load(root, r, &p.staged)? {
            Some(c) => Some(c),
            None => {
                return Err(format!(
                    "{}: no such file under root (strip {strip}). If the patch names carry a directory prefix, set strip; if the file is meant to be created, the patch needs `--- /dev/null`.",
                    slash(r)
                ));
            }
        },
        None => {
            if let Some(w) = &t.write {
                if load(root, w, &p.staged)?.is_some() {
                    return Err(format!(
                        "{}: already exists, but the patch creates it. Diff against the existing file instead.",
                        slash(w)
                    ));
                }
            }
            None
        }
    };
    let base: &[u8] = old.as_deref().unwrap_or(b"");
    let shown = rep.path.clone();
    match apply_file(old.as_deref(), fp, opts) {
        Ok(res) => {
            let positions = match &res {
                Some(a) => a.positions.clone(),
                None => check_hunks(base, &fp.hunks, opts)
                    .map(|a| a.positions)
                    .unwrap_or_default(),
            };
            for (i, h) in fp.hunks.iter().enumerate() {
                rep.hunks.push(hunk_ok(i, h, positions.get(i).copied()));
            }
            if let Some(w) = &t.write {
                // Permissions: the patch's new mode, else whatever the file it
                // was read from has (a rename or copy keeps the executable bit,
                // as git apply does), followed through earlier file patches.
                let mode = fp
                    .new_mode
                    .or_else(|| t.read.as_ref().and_then(|r| p.modes.get(r).copied()));
                let src = t
                    .read
                    .as_ref()
                    .map(|r| p.perm_src.get(r).cloned().unwrap_or_else(|| r.clone()));
                match mode {
                    Some(m) => p.modes.insert(w.clone(), m),
                    None => p.modes.remove(w),
                };
                match src {
                    Some(s) => p.perm_src.insert(w.clone(), s),
                    None => p.perm_src.remove(w),
                };
            }
            if let Some(r) = &t.remove {
                p.staged.insert(r.clone(), None);
                if t.write.as_ref() != Some(r) {
                    p.modes.remove(r);
                    p.perm_src.remove(r);
                }
            }
            if let Some(w) = &t.write {
                p.staged
                    .insert(w.clone(), Some(res.map(|a| a.content).unwrap_or_default()));
            }
            Ok(())
        }
        Err(errs) => {
            rep.status = "refused";
            // apply_file's whole-file deletion check reports a pseudo hunk.
            if errs.len() == 1 && errs[0].header == "(delete)" {
                let (left, pos) = check_hunks(base, &fp.hunks, opts)
                    .map(|a| (a.content.len(), a.positions))
                    .unwrap_or_default();
                p.refused += 1;
                p.not_found += 1;
                for (i, h) in fp.hunks.iter().enumerate() {
                    rep.hunks.push(hunk_ok(i, h, pos.get(i).copied()));
                }
                rep.error = Some(format!(
                    "{shown}: the patch deletes the file, but its hunks remove only part of it ({left} bytes would remain). The file changed since the patch was made; re-read it."
                ));
                return Ok(());
            }
            p.refused += errs.len();
            let bad: BTreeMap<usize, &ApplyError> = errs.iter().map(|e| (e.hunk, e)).collect();
            // Hunks that did match: the refused ones are skipped without
            // touching the image, so applying the rest alone reproduces
            // exactly the positions they had in the full run.
            let kept: Vec<Hunk<'_>> = fp
                .hunks
                .iter()
                .enumerate()
                .filter(|(i, _)| !bad.contains_key(i))
                .map(|(_, h)| h.clone())
                .collect();
            let kept_pos = apply_hunks(base, &kept, opts).map(|a| a.positions).ok();
            let mut k = 0;
            for (i, h) in fp.hunks.iter().enumerate() {
                match bad.get(&i) {
                    Some(e) => {
                        match e.kind {
                            HunkError::Ambiguous { .. } => p.ambiguous += 1,
                            _ => p.not_found += 1,
                        }
                        rep.hunks.push(hunk_refused(e, h, base, &shown));
                    }
                    None => {
                        rep.hunks.push(hunk_ok(
                            i,
                            h,
                            kept_pos.as_ref().and_then(|v| v.get(k).copied()),
                        ));
                        k += 1;
                    }
                }
            }
            Ok(())
        }
    }
}

fn hunk_base(i: usize, h: &Hunk<'_>, status: &str) -> Vec<(&'static str, Json)> {
    vec![
        ("index", n((i + 1) as u64)),
        ("header", s(h.header())),
        ("patch_line", n(h.patch_line as u64)),
        ("status", s(status)),
    ]
}

fn hunk_ok(i: usize, h: &Hunk<'_>, line: Option<usize>) -> Json {
    let mut v = hunk_base(i, h, "ok");
    v.push((
        "line",
        line.filter(|&l| l > 0)
            .map(|l| n(l as u64))
            .unwrap_or_else(null),
    ));
    obj(v)
}

fn hunk_refused(e: &ApplyError, h: &Hunk<'_>, base: &[u8], file: &str) -> Json {
    match &e.kind {
        HunkError::Ambiguous { lines, git_pick } => {
            let mut v = hunk_base(e.hunk, h, "ambiguous");
            let list: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
            v.push((
                "candidates",
                arr(lines.iter().map(|&l| n(l as u64)).collect()),
            ));
            v.push(("git_would_pick", n(*git_pick as u64)));
            v.push((
                "hint",
                s(format!(
                    "The context of this hunk occurs {} times in {file} (lines {}); git apply would have silently used line {git_pick}. Add unchanged lines from around the intended spot until the context occurs once, or call diff_unique with path and the intended new content.",
                    lines.len(),
                    list.join(", ")
                )),
            ));
            obj(v)
        }
        HunkError::NotFound { closest } => {
            let mut v = hunk_base(e.hunk, h, "not_found");
            let pre: Vec<&[u8]> = h.preimage().collect();
            match closest {
                Some((line, matching, first)) => {
                    let expected = pre.get(*first).map(|l| quote(l));
                    let found = if *first < pre.len() {
                        nth_line(base, line + first).map(quote)
                    } else {
                        None
                    };
                    let hint = if *first >= pre.len() {
                        // Every line matches there; git's anchoring rule rejects the position.
                        let at_start = h.old_start == 0 || h.old_start == 1;
                        let at_end = h.trailing == 0;
                        let rule = match (at_start, at_end) {
                            (true, true) => {
                                "it has no context before or after its change and starts at line 1, so git applies it only if its lines are the whole file"
                            }
                            (true, false) => {
                                "it starts at line 1 of the old file, so git applies it only at the top of the file"
                            }
                            _ => {
                                "it has no context after its change, so git applies it only at the end of the file"
                            }
                        };
                        format!(
                            "All {} lines of this hunk occur at line {line} of {file}, but {rule}. The file differs from what the patch expects; re-read it and rebuild the change (diff_unique).",
                            pre.len()
                        )
                    } else {
                        match (&expected, &found) {
                            (Some(x), Some(f)) => format!(
                                "No place in {file} matches this hunk. Nearest: line {line}, where {matching} of {} lines match; hunk line {} expects {x:?} but the file has {f:?}. Re-read the file there and rebuild the change against its current content (diff_unique).",
                                pre.len(),
                                first + 1
                            ),
                            _ => format!(
                                "No place in {file} matches this hunk. Nearest: line {line}, where {matching} of {} lines match. Re-read the file there and rebuild the change against its current content (diff_unique).",
                                pre.len()
                            ),
                        }
                    };
                    v.push((
                        "closest",
                        obj(vec![
                            ("line", n(*line as u64)),
                            ("matching", n(*matching as u64)),
                            ("of", n(pre.len().max(1) as u64)),
                            ("first_difference", n((first + 1) as u64)),
                            ("expected", expected.map(s).unwrap_or_else(null)),
                            ("found", found.map(s).unwrap_or_else(null)),
                        ]),
                    ));
                    v.push(("hint", s(hint)));
                }
                None => {
                    v.push(("closest", null()));
                    v.push((
                        "hint",
                        s(format!(
                            "None of this hunk's lines occur in {file} where git would accept them: the patch was made for a different file or version. Check the path and strip, then rebuild the change against the current content (diff_unique)."
                        )),
                    ));
                }
            }
            obj(v)
        }
        HunkError::Moved { lines } => {
            // Selection::Exact is never used here; report it as ambiguous-like.
            let mut v = hunk_base(e.hunk, h, "ambiguous");
            v.push((
                "candidates",
                arr(lines.iter().map(|&l| n(l as u64)).collect()),
            ));
            obj(v)
        }
    }
}

/// Line `k` (1-based) of `text`, without its line terminator.
fn nth_line(text: &[u8], k: usize) -> Option<&[u8]> {
    if k == 0 {
        return None;
    }
    text.split_inclusive(|&c| c == b'\n').nth(k - 1)
}

fn quote(l: &[u8]) -> String {
    let l = l.strip_suffix(b"\n").unwrap_or(l);
    let mut t = String::from_utf8_lossy(l).into_owned();
    if t.len() > QUOTE_BYTES {
        let mut cut = QUOTE_BYTES;
        while !t.is_char_boundary(cut) {
            cut -= 1;
        }
        t.truncate(cut);
        t.push('…');
    }
    t
}

fn next_steps(p: &Plan, ok: bool, dry_run: bool) -> Vec<String> {
    let mut v = Vec::new();
    if ok {
        if dry_run {
            v.push(String::from("Nothing was written. Call patch_apply again with dry_run false to write these changes."));
        }
        return v;
    }
    if p.ambiguous > 0 {
        v.push(String::from(
            "For each ambiguous hunk, do not pick a candidate by guessing: rebuild the change with diff_unique (path and the intended new content) so every hunk matches exactly one place, then apply that diff.",
        ));
    }
    if p.not_found > 0 {
        v.push(String::from("For each not_found hunk, re-read the file near `closest.line`: it differs from what the patch expects. Rebuild the change against the current content with diff_unique."));
    }
    if p.errors > 0 {
        v.push(String::from("Fix the problems in files[].error (strip, missing or existing file, path outside root) and call again."));
    }
    v.push(String::from(
        "Nothing was written: the whole patch is applied or none of it.",
    ));
    v
}

fn display_name(fp: &FilePatch<'_>, strip: usize) -> String {
    let name = fp.new_name.as_ref().or(fp.old_name.as_ref());
    match name {
        Some(nm) => String::from_utf8_lossy(nm.stripped(strip).unwrap_or(&nm.path)).into_owned(),
        None => String::from("(unnamed)"),
    }
}

fn target(
    fp: &FilePatch<'_>,
    strip: usize,
    root: &Path,
    staged: &BTreeMap<PathBuf, Option<Vec<u8>>>,
) -> Result<Target, String> {
    let name = |nm: &Option<patchguard::Name>| -> Result<Option<PathBuf>, String> {
        match nm {
            None => Ok(None),
            Some(nm) => {
                let st = nm.stripped(strip).ok_or_else(|| {
                    format!("cannot strip {strip} leading components from {:?}; set strip to a smaller value", String::from_utf8_lossy(&nm.path))
                })?;
                rel_path(st).map(Some)
            }
        }
    };
    let old = name(&fp.old_name)?;
    let new = name(&fp.new_name)?;
    let exists = |q: &PathBuf| {
        staged
            .get(q)
            .map(|c| c.is_some())
            .unwrap_or_else(|| std::fs::symlink_metadata(root.join(q)).is_ok())
    };
    let t = if fp.is_new {
        let w = new.ok_or("new file without a name")?;
        Target {
            read: None,
            write: Some(w),
            remove: None,
        }
    } else if fp.is_delete {
        let r = old.ok_or("deleted file without a name")?;
        Target {
            read: Some(r.clone()),
            write: None,
            remove: Some(r),
        }
    } else if fp.is_git {
        let r = old.ok_or("missing old name")?;
        let w = new.unwrap_or_else(|| r.clone());
        let remove = if fp.is_rename && w != r {
            Some(r.clone())
        } else {
            None
        };
        Target {
            read: Some(r),
            write: Some(w),
            remove,
        }
    } else {
        // Traditional patch: like GNU patch, use whichever name exists, preferring the new one.
        let q = match (&old, &new) {
            (_, Some(nw)) if exists(nw) => nw.clone(),
            (Some(o), _) if exists(o) => o.clone(),
            (_, Some(nw)) => nw.clone(),
            (Some(o), None) => o.clone(),
            (None, None) => return Err(String::from("file patch without names")),
        };
        Target {
            read: Some(q.clone()),
            write: Some(q),
            remove: None,
        }
    };
    Ok(t)
}

/// Write the staged tree: every new content goes to a temporary file next to
/// its target first; only when all of them are written are they renamed into
/// place and the deletions done. A failure while writing temporaries removes
/// them (and any directory created for them) and leaves the tree unchanged.
fn commit(root: &Path, plan: &Plan) -> Result<(), String> {
    let staged = &plan.staged;
    let pid = std::process::id();
    let mut temps: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut made_dirs: Vec<PathBuf> = Vec::new();
    let rollback = |temps: &[(PathBuf, PathBuf)], made: &[PathBuf]| {
        for (t, _) in temps {
            let _ = std::fs::remove_file(t);
        }
        for d in made.iter().rev() {
            let _ = std::fs::remove_dir_all(d);
        }
    };
    for (i, (rel, content)) in staged.iter().enumerate() {
        let Some(bytes) = content else { continue };
        let full = root.join(rel);
        let parent = full.parent().unwrap_or(root).to_path_buf();
        if !parent.is_dir() {
            // Remember the topmost directory this call creates.
            let mut top = parent.clone();
            while let Some(up) = top.parent() {
                if up.is_dir() || up == root {
                    break;
                }
                top = up.to_path_buf();
            }
            if let Err(e) = std::fs::create_dir_all(&parent) {
                rollback(&temps, &made_dirs);
                return Err(format!(
                    "{}: cannot create directory: {e}; nothing was written",
                    slash(rel)
                ));
            }
            made_dirs.push(top);
        }
        let fname = full
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default();
        let tmp = parent.join(format!(".{fname}.devfacts-{pid}-{i}.tmp"));
        let w = std::fs::write(&tmp, bytes).and_then(|()| {
            set_mode(
                &tmp,
                plan.modes.get(rel).copied(),
                plan.perm_src.get(rel).map(|s| root.join(s)),
            )
        });
        if let Err(e) = w {
            let _ = std::fs::remove_file(&tmp);
            rollback(&temps, &made_dirs);
            return Err(format!(
                "{}: cannot write: {e}; nothing was written",
                slash(rel)
            ));
        }
        temps.push((tmp, full));
    }
    let mut done: Vec<String> = Vec::new();
    for (k, (tmp, full)) in temps.iter().enumerate() {
        if let Err(e) = std::fs::rename(tmp, full) {
            rollback(&temps[k..], &[]);
            return Err(format!(
                "{}: cannot replace the file: {e}. Already written: {}. Inspect these files.",
                full.display(),
                if done.is_empty() {
                    String::from("none")
                } else {
                    done.join(", ")
                }
            ));
        }
        done.push(full.display().to_string());
    }
    for (rel, content) in staged {
        if content.is_none() {
            let full = root.join(rel);
            if std::fs::symlink_metadata(&full).is_ok() {
                std::fs::remove_file(&full).map_err(|e| {
                    format!(
                        "{}: cannot delete: {e}. All other changes were written.",
                        slash(rel)
                    )
                })?;
            }
        }
    }
    Ok(())
}

/// Give `tmp` the patch's mode, else the permissions of the file its content
/// was read from (the file it replaces, or the source of a rename or copy).
fn set_mode(tmp: &Path, mode: Option<u32>, from: Option<PathBuf>) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Some(m) = mode {
            return std::fs::set_permissions(tmp, std::fs::Permissions::from_mode(m & 0o777));
        }
    }
    #[cfg(not(unix))]
    let _ = mode;
    if let Some(meta) = from.and_then(|f| std::fs::symlink_metadata(f).ok()) {
        if meta.is_file() {
            std::fs::set_permissions(tmp, meta.permissions())?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// diff_unique

const DIFF_DESCRIPTION: &str = "\
Write a unified diff in which every hunk matches exactly one place in the original, so it cannot be applied \
to the wrong copy of a repeated block. Use this whenever you hand a patch to someone (a user, a PR comment, \
another tool, patch_apply) instead of writing @@ hunks by hand or passing on `git diff` output, whose 3 lines \
of context may also occur elsewhere in the file. Context is widened only where needed. Give either path (a \
file under root, read from disk; a missing file makes a creation diff) or old_content, plus the complete \
new_content. The result is a plain unified diff that git apply and GNU patch accept too; nothing is written.";

const DIFF_INPUT: &str = r#"{
  "type": "object",
  "properties": {
    "root": {"type": "string", "description": "Directory path is relative to. Default: $CLAUDE_PROJECT_DIR, else the server's working directory."},
    "path": {"type": "string", "minLength": 1, "description": "File under root to diff against (the original). Give path or old_content, not both."},
    "old_content": {"type": "string", "maxLength": 16777216, "description": "Original text, when there is no file on disk."},
    "new_content": {"type": "string", "maxLength": 16777216, "description": "The complete new text of the file."},
    "label": {"type": "string", "minLength": 1, "description": "File name for the --- a/ and +++ b/ lines. Default: path, else \"file\"."},
    "context": {"type": "integer", "minimum": 1, "maximum": 1000, "description": "Minimum context lines (default 3); widened per hunk where needed."}
  },
  "required": ["new_content"],
  "additionalProperties": false
}"#;

const DIFF_OUTPUT: &str = r#"{
  "type": "object",
  "properties": {
    "diff": {"type": "string", "description": "Unified diff; empty when there is no difference."},
    "identical": {"type": "boolean"},
    "old_label": {"type": "string"},
    "new_label": {"type": "string"},
    "hunks": {
      "type": "array",
      "items": {
        "type": "object",
        "properties": {
          "header": {"type": "string"},
          "old_start": {"type": "integer", "minimum": 0},
          "old_lines": {"type": "integer", "minimum": 0},
          "new_start": {"type": "integer", "minimum": 0},
          "new_lines": {"type": "integer", "minimum": 0},
          "context": {"type": "integer", "minimum": 0, "description": "Context lines this hunk needed on each side."},
          "anchored": {"type": "boolean", "description": "False only when the rest of the file after the change also occurs earlier, so only the context above the change is unique."},
          "matches": {"type": "integer", "minimum": 0, "description": "Places in the original where the hunk matches under git's rules (1 = unique)."}
        },
        "required": ["header", "old_start", "old_lines", "new_start", "new_lines", "context", "anchored", "matches"],
        "additionalProperties": false
      }
    },
    "widened": {"type": "integer", "minimum": 0, "description": "Hunks that needed more than the requested context."},
    "verified": {"type": "boolean", "description": "The diff was re-parsed and applied to the original with the unique-match rule and gave new_content exactly."},
    "notes": {"type": "array", "items": {"type": "string"}}
  },
  "required": ["diff", "identical", "old_label", "new_label", "hunks", "widened", "verified", "notes"],
  "additionalProperties": false
}"#;

fn diff_unique() -> Tool {
    Tool::new(
        "diff_unique",
        "Make a diff whose hunks match exactly one place",
        DIFF_DESCRIPTION,
        DIFF_INPUT,
        diff_tool,
    )
    .output_schema(DIFF_OUTPUT)
    .read_only()
    .idempotent()
}

fn diff_tool(args: &Json) -> ToolResult {
    let new = json::get(args, "new_content")
        .and_then(json::as_str)
        .unwrap_or("");
    let path = json::get(args, "path").and_then(json::as_str);
    let old_content = json::get(args, "old_content").and_then(json::as_str);
    let label = json::get(args, "label").and_then(json::as_str);
    let context = json::get(args, "context")
        .and_then(json::as_u64)
        .unwrap_or(3) as usize;
    if new.len() > MAX_CONTENT_BYTES || old_content.is_some_and(|o| o.len() > MAX_CONTENT_BYTES) {
        return ToolResult::error(format!(
            "content larger than {MAX_CONTENT_BYTES} bytes; diff a smaller file"
        ));
    }
    let mut notes = Vec::new();
    let (old, old_label, new_label): (Vec<u8>, String, String) = match (path, old_content) {
        (Some(_), Some(_)) => {
            return ToolResult::error(
                "give either path (read the original from disk) or old_content, not both",
            );
        }
        (None, None) => {
            return ToolResult::error(
                "give path (a file under root) or old_content, together with new_content",
            );
        }
        (None, Some(o)) => {
            let l = label.unwrap_or("file");
            (o.as_bytes().to_vec(), format!("a/{l}"), format!("b/{l}"))
        }
        (Some(p), None) => {
            // Absolute paths inside the root are accepted, as by the other tools.
            let (root, given) =
                match Root::from_args(args).and_then(|r| r.resolve(p).map(|g| (r.dir, g.rel))) {
                    Ok(x) => x,
                    Err(e) => return ToolResult::error(e),
                };
            let rel =
                match rel_path(given.as_bytes()).and_then(|r| check_path(&root, &r).map(|()| r)) {
                    Ok(r) => r,
                    Err(e) => return ToolResult::error(e),
                };
            let l = label.map(String::from).unwrap_or_else(|| slash(&rel));
            match load(&root, &rel, &BTreeMap::new()) {
                Err(e) => return ToolResult::error(e),
                Ok(None) => {
                    notes.push(format!(
                        "{} does not exist under root: this is a creation diff (--- /dev/null).",
                        slash(&rel)
                    ));
                    (Vec::new(), String::from("/dev/null"), format!("b/{l}"))
                }
                Ok(Some(bytes)) => {
                    if std::str::from_utf8(&bytes).is_err() {
                        return ToolResult::error(format!(
                            "{}: not UTF-8 text; diff_unique works on text files",
                            slash(&rel)
                        ));
                    }
                    (bytes, format!("a/{l}"), format!("b/{l}"))
                }
            }
        }
    };
    let newb = new.as_bytes();
    if old.ends_with(b"\n") && !newb.is_empty() && !newb.ends_with(b"\n") {
        notes.push(String::from("new_content has no final newline but the original has one; the diff removes it (\\ No newline at end of file). Add a trailing newline to new_content if that is not intended."));
    }
    let opts = DiffOptions {
        context,
        unique: true,
    };
    let hs = diff_hunks(&old, newb, &opts);
    let text = unified_diff(
        &old,
        newb,
        old_label.as_bytes(),
        new_label.as_bytes(),
        &opts,
    );
    let counts = match_counts(&old, &hs);
    let diff = match String::from_utf8(text) {
        Ok(d) => d,
        Err(_) => return ToolResult::error("internal error: diff of UTF-8 inputs is not UTF-8"),
    };
    let mut hunks = Vec::new();
    let mut verified = diff.is_empty() && old == newb;
    if !diff.is_empty() {
        match parse(diff.as_bytes()) {
            Ok(p) if p.files.len() == 1 && p.files[0].hunks.len() == hs.len() => {
                for (i, h) in p.files[0].hunks.iter().enumerate() {
                    let g = &hs[i];
                    hunks.push(obj(vec![
                        ("header", s(h.header())),
                        ("old_start", n(h.old_start as u64)),
                        ("old_lines", n(h.old_lines as u64)),
                        ("new_start", n(h.new_start as u64)),
                        ("new_lines", n(h.new_lines as u64)),
                        ("context", n(g.context as u64)),
                        ("anchored", b(g.anchored)),
                        ("matches", n(counts.get(i).copied().unwrap_or(0) as u64)),
                    ]));
                    if !g.anchored {
                        notes.push(format!(
                            "hunk {} is anchored only above the change: the file's remaining {} lines also occur earlier in the file.",
                            i + 1,
                            g.trailing()
                        ));
                    }
                }
                let ao = ApplyOptions {
                    selection: Selection::Unique,
                    unidiff_zero: false,
                };
                verified =
                    apply_hunks(&old, &p.files[0].hunks, &ao).is_ok_and(|a| a.content == newb);
            }
            _ => verified = false,
        }
    }
    let widened = hs.iter().filter(|g| g.context > context).count();
    let summary = if diff.is_empty() {
        String::from("No differences: new_content equals the original.")
    } else {
        let mut t = format!(
            "Diff with {} hunk{}; each matches exactly one place in the original",
            hs.len(),
            if hs.len() == 1 { "" } else { "s" }
        );
        if widened > 0 {
            t.push_str(&format!(
                " ({widened} needed more than {context} lines of context)"
            ));
        }
        t.push('.');
        t
    };
    let structured = obj(vec![
        ("diff", s(diff.clone())),
        ("identical", b(diff.is_empty())),
        ("old_label", s(old_label)),
        ("new_label", s(new_label)),
        ("hunks", arr(hunks)),
        ("widened", n(widened as u64)),
        ("verified", b(verified)),
        ("notes", arr(notes.into_iter().map(s).collect())),
    ]);
    ToolResult::ok(summary, structured)
}

// ---------------------------------------------------------------------------
// Paths

/// The directory paths are relative to (see [`crate::root`]): `root`, else
/// `$CLAUDE_PROJECT_DIR`, else the working directory; canonical, so the link
/// checks below it are exact.
fn root_dir(args: &Json) -> Result<PathBuf, String> {
    Root::from_args(args).map(|r| r.dir)
}

/// A patch or argument path as a relative path that cannot leave root.
fn rel_path(raw: &[u8]) -> Result<PathBuf, String> {
    let st = std::str::from_utf8(raw)
        .map_err(|_| format!("path is not UTF-8: {:?}", String::from_utf8_lossy(raw)))?;
    let p = Path::new(st);
    if st.is_empty() {
        return Err(String::from("empty path"));
    }
    if p.has_root() || p.is_absolute() {
        return Err(format!(
            "{st}: absolute paths are refused; paths are relative to root"
        ));
    }
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::Normal(x) => {
                if x.to_str().is_some_and(|x| x.eq_ignore_ascii_case(".git")) {
                    return Err(format!("{st}: refusing to touch files inside .git"));
                }
                out.push(x);
            }
            Component::CurDir => {}
            Component::ParentDir => {
                return Err(format!(
                    "{st}: '..' is refused; paths must stay inside root"
                ));
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(format!(
                    "{st}: absolute paths are refused; paths are relative to root"
                ));
            }
        }
    }
    if out.as_os_str().is_empty() {
        return Err(format!("{st}: names a directory, not a file"));
    }
    Ok(out)
}

/// Refuse a path that goes through a symbolic link, or through a file where
/// a directory is needed, or that names a directory.
fn check_path(root: &Path, rel: &Path) -> Result<(), String> {
    let mut cur = root.to_path_buf();
    let comps: Vec<Component<'_>> = rel.components().collect();
    for (i, c) in comps.iter().enumerate() {
        cur.push(c);
        let last = i + 1 == comps.len();
        match std::fs::symlink_metadata(&cur) {
            Ok(m) if m.file_type().is_symlink() => {
                return Err(format!(
                    "{}: {} is a symbolic link; patch tools do not follow links",
                    slash(rel),
                    slash(cur.strip_prefix(root).unwrap_or(&cur))
                ));
            }
            Ok(m) if !last && !m.is_dir() => {
                return Err(format!(
                    "{}: {} is not a directory",
                    slash(rel),
                    slash(cur.strip_prefix(root).unwrap_or(&cur))
                ));
            }
            Ok(m) if last && m.is_dir() => return Err(format!("{}: is a directory", slash(rel))),
            Ok(m) if last && !m.is_file() => {
                return Err(format!("{}: not a regular file", slash(rel)));
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(format!("{}: {e}", slash(rel))),
        }
    }
    Ok(())
}

/// Current content of `rel`: staged by an earlier file patch, else on disk
/// (`None` if absent). The path must have passed [`check_path`].
fn load(
    root: &Path,
    rel: &Path,
    staged: &BTreeMap<PathBuf, Option<Vec<u8>>>,
) -> Result<Option<Vec<u8>>, String> {
    if let Some(c) = staged.get(rel) {
        return Ok(c.clone());
    }
    let full = root.join(rel);
    let meta = match std::fs::symlink_metadata(&full) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", slash(rel))),
    };
    if !meta.is_file() {
        return Err(format!("{}: not a regular file", slash(rel)));
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(format!(
            "{}: {} bytes, larger than the {MAX_FILE_BYTES}-byte limit",
            slash(rel),
            meta.len()
        ));
    }
    std::fs::read(&full)
        .map(Some)
        .map_err(|e| format!("{}: {e}", slash(rel)))
}

fn slash(p: &Path) -> String {
    let parts: Vec<String> = p
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    parts.join("/")
}
