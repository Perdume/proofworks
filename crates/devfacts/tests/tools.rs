//! Tool behaviour that the oracles do not reach: schemas, argument errors,
//! the root confinement, search orders and the traps each tool exists for.

mod common;
use common::*;
use std::path::Path;

// ---------------------------------------------------------------------------
// schemas
// ---------------------------------------------------------------------------

/// The JSON Schema keywords mcpserve::schema::validate understands.
const SUBSET: &[&str] = &[
    "type", "properties", "required", "additionalProperties", "items", "enum", "const", "minimum", "maximum",
    "minItems", "maxItems", "minLength", "maxLength", "anyOf", "oneOf", "description", "title", "default", "examples",
];

fn check_subset(schema: &Json, at: &str, problems: &mut Vec<String>) {
    let Json::Object(pairs) = schema else {
        problems.push(format!("{at}: a schema must be an object"));
        return;
    };
    for (k, v) in pairs {
        if !SUBSET.contains(&k.as_str()) {
            problems.push(format!("{at}: keyword {k} is outside the validator's subset"));
        }
        match (k.as_str(), v) {
            ("properties", Json::Object(props)) => {
                for (name, sub) in props {
                    check_subset(sub, &format!("{at}.{name}"), problems);
                }
            }
            ("items", sub) => check_subset(sub, &format!("{at}[]"), problems),
            ("anyOf" | "oneOf", Json::Array(alts)) => {
                for (i, sub) in alts.iter().enumerate() {
                    check_subset(sub, &format!("{at}|{i}"), problems);
                }
            }
            ("additionalProperties", Json::Bool(_)) => {}
            ("additionalProperties", _) => problems.push(format!("{at}: additionalProperties must be a boolean")),
            _ => {}
        }
        if k == "properties" && !pairs.iter().any(|(k, _)| k == "additionalProperties") {
            problems.push(format!("{at}: an object schema states additionalProperties"));
        }
    }
}

const REPO_TOOLS: [&str; 4] = ["gitignore_check", "gitignore_whatif", "codeowners_lookup", "editorconfig_resolve"];

#[test]
fn every_tool_is_well_formed() {
    let server = devfacts::server();
    let tools = server.tools();
    let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
    // Later tool groups append after the repository tools; names stay unique.
    assert_eq!(names[..REPO_TOOLS.len()], REPO_TOOLS);
    let mut unique = names.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), names.len(), "tool names are unique");
    let mut problems = Vec::new();
    for t in tools {
        // snake_case: lower-case letters, digits (not first) and underscores, e.g. k8s_quantity
        assert!(
            t.name.starts_with(|c: char| c.is_ascii_lowercase())
                && t.name.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_'),
            "{}: snake_case",
            t.name
        );
        assert!(!t.title.is_empty() && t.description.len() > 100, "{}: title and a description that says when to use it", t.name);
        if REPO_TOOLS.contains(&t.name.as_str()) {
            assert!(t.annotations.read_only && t.annotations.idempotent && !t.annotations.destructive, "{}: read-only", t.name);
        }
        assert!(!(t.annotations.read_only && t.annotations.destructive), "{}: read-only tools are never destructive", t.name);
        check_subset(&t.input_schema, &format!("{} input", t.name), &mut problems);
        assert_eq!(get(&t.input_schema, "additionalProperties"), Some(&Json::Bool(false)), "{}", t.name);
        let out = t.output_schema.as_ref().unwrap_or_else(|| panic!("{}: outputSchema", t.name));
        check_subset(out, &format!("{} output", t.name), &mut problems);
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    let instructions = devfacts::instructions();
    for t in tools {
        assert!(instructions.contains(&t.name), "instructions list {}", t.name);
    }
}

#[test]
fn arguments_outside_the_schema_are_tool_errors() {
    let e = err("gitignore_check", obj(vec![("paths", strings(&["a"])), ("bogus", b(true))]));
    assert!(e.contains("bogus"), "{e}");
    let e = err("gitignore_check", obj(vec![]));
    assert!(e.contains("paths"), "{e}");
    let many: Vec<Json> = (0..1001).map(|i| s(format!("f{i}"))).collect();
    let e = err("gitignore_check", obj(vec![("paths", arr(many))]));
    assert!(e.contains("1000") || e.contains("items"), "{e}");
    let e = err("codeowners_lookup", obj(vec![("paths", strings(&[]))]));
    assert!(!e.is_empty());
    let e = err("gitignore_whatif", obj(vec![("edits", arr(vec![obj(vec![("file", s(".gitignore"))])]))]));
    assert!(e.contains("exactly one of append or replace"), "{e}");
}

// ---------------------------------------------------------------------------
// the root
// ---------------------------------------------------------------------------

#[test]
fn paths_cannot_leave_the_root() {
    let root = tmpdir("escape");
    let outside = tmpdir("escape-outside");
    write(&outside, ".editorconfig", b"root = true\n[*]\nindent_size = 8\n");
    write(&outside, "CODEOWNERS", b"* @outsider\n");
    write(&root, "x", b"");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
    let r = s(root.to_string_lossy());
    let outside_abs = outside.join("a.rs").to_string_lossy().into_owned();
    for bad in ["../x", "a/../../x", outside_abs.as_str(), "link/a.rs"] {
        if bad.starts_with("link") && cfg!(not(unix)) {
            continue;
        }
        let e = err("gitignore_check", obj(vec![("root", r.clone()), ("paths", strings(&[bad]))]));
        assert!(e.contains("root") || e.contains(".."), "{bad}: {e}");
        let e = err("editorconfig_resolve", obj(vec![("root", r.clone()), ("paths", strings(&[bad]))]));
        assert!(e.contains("root") || e.contains(".."), "{bad}: {e}");
        let e = err("codeowners_lookup", obj(vec![("root", r.clone()), ("paths", strings(&[bad]))]));
        assert!(e.contains("root") || e.contains(".."), "{bad}: {e}");
        let edit = obj(vec![("file", s(format!("{bad}/.gitignore"))), ("append", s("*\n"))]);
        let e = err("gitignore_whatif", obj(vec![("root", r.clone()), ("edits", arr(vec![edit]))]));
        assert!(e.contains("root") || e.contains(".."), "{bad}: {e}");
    }
    let e = err("codeowners_lookup", obj(vec![("root", r.clone()), ("codeowners_path", s("link/CODEOWNERS")), ("paths", strings(&["x"]))]));
    assert!(e.contains("leads out of the root"), "{e}");
    let e = err("gitignore_check", obj(vec![("root", s(root.join("missing").to_string_lossy())), ("paths", strings(&["x"]))]));
    assert!(e.contains("root"), "{e}");
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&outside);
}

#[test]
fn absolute_paths_inside_the_root_are_accepted() {
    let root = tmpdir("abs");
    write(&root, ".gitignore", b"*.log\n");
    let abs = root.join("a.log").to_string_lossy().into_owned();
    let got = ok("gitignore_check", obj(vec![("root", s(root.to_string_lossy())), ("paths", strings(&[&abs]))]));
    let r = &arr_of(&got, "results")[0];
    assert_eq!(str_of(r, "path"), "a.log");
    assert!(bool_of(r, "ignored"));
    let _ = std::fs::remove_dir_all(&root);
}

// ---------------------------------------------------------------------------
// gitignore_check
// ---------------------------------------------------------------------------

fn repo_with(files: &[(&str, &str)]) -> std::path::PathBuf {
    let root = tmpdir("repo");
    git(&root, &["init", "-q"]);
    for (p, c) in files {
        write(&root, p, c.as_bytes());
    }
    root
}

#[test]
fn the_traps_gitignore_check_exists_for() {
    let root = repo_with(&[
        (".gitignore", "build/\n!build/keep.txt\n*.log\n!important.log\n"),
        ("build/keep.txt", ""),
        ("build/sub/x.o", ""),
        ("debug.log", ""),
        ("important.log", ""),
        ("secret.log", ""),
        ("src/main.rs", ""),
    ]);
    git(&root, &["add", "-f", "secret.log", "src/main.rs"]);
    let got = ok(
        "gitignore_check",
        obj(vec![
            ("root", s(root.to_string_lossy())),
            ("paths", strings(&["build/keep.txt", "secret.log", "important.log", "debug.log", "src/main.rs", "build/", "src", "new/file.log"])),
        ]),
    );
    let rs = arr_of(&got, "results");
    // a negation inside an excluded directory is never applied
    assert!(bool_of(&rs[0], "ignored"));
    assert_eq!(str_of(get(&rs[0], "decided_by").unwrap(), "pattern"), "build/");
    assert_eq!(get(&rs[0], "excluded_dir"), Some(&s("build")));
    assert_eq!(str_of(&arr_of(&rs[0], "unreachable")[0], "pattern"), "!build/keep.txt");
    assert!(str_of(&rs[0], "fix").contains("change `build/` to `build/*`"));
    // a tracked file is not ignored, whatever .gitignore says
    assert!(bool_of(&rs[1], "tracked") && !bool_of(&rs[1], "ignored") && bool_of(&rs[1], "rule_ignores"));
    assert!(str_of(&rs[1], "fix").contains("git rm --cached -- secret.log"));
    // a later negation re-includes; the earlier rule is listed as overridden
    assert!(!bool_of(&rs[2], "ignored"));
    assert!(bool_of(get(&rs[2], "decided_by").unwrap(), "negative"));
    assert_eq!(str_of(&arr_of(&rs[2], "overridden")[0], "pattern"), "*.log");
    assert!(bool_of(&rs[3], "ignored") && get(&rs[3], "fix") == Some(&Json::Null));
    assert!(!bool_of(&rs[4], "ignored") && bool_of(&rs[4], "tracked"));
    assert!(bool_of(&rs[5], "is_dir") && bool_of(&rs[5], "ignored"));
    assert!(bool_of(&rs[6], "is_dir") && bool_of(&rs[6], "tracked"), "a directory holding tracked files is tracked");
    assert!(!bool_of(&rs[7], "exists") && bool_of(&rs[7], "ignored"), "paths need not exist");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_root_below_the_top_of_the_working_tree() {
    let top = repo_with(&[(".gitignore", "web/dist/\n"), ("web/.gitignore", "*.map\n"), ("web/dist/a.js", ""), ("web/a.js.map", "")]);
    let root = top.join("web");
    let got = ok("gitignore_check", obj(vec![("root", s(root.to_string_lossy())), ("paths", strings(&["dist/a.js", "a.js.map", "a.js"]))]));
    let info = get(&got, "repository").unwrap();
    assert_eq!(str_of(info, "top"), top.to_string_lossy());
    let rs = arr_of(&got, "results");
    assert_eq!(str_of(&rs[0], "path"), "dist/a.js");
    assert_eq!(get(&rs[0], "excluded_dir"), Some(&s("dist")), "root-relative");
    assert_eq!(str_of(get(&rs[1], "decided_by").unwrap(), "source"), "web/.gitignore", "sources stay top-relative");
    assert!(!bool_of(&rs[2], "ignored"));
    // whatif from the subdirectory
    let edit = obj(vec![("file", s(".gitignore")), ("append", s("!*.map\n"))]);
    let got = ok("gitignore_whatif", obj(vec![("root", s(root.to_string_lossy())), ("edits", arr(vec![edit]))]));
    let inc = arr_of(&got, "newly_included");
    assert_eq!(inc.len(), 1);
    assert_eq!(str_of(&inc[0], "path"), "a.js.map");
    assert_eq!(str_of(&arr_of(&got, "edits")[0], "source"), "web/.gitignore");
    let _ = std::fs::remove_dir_all(&top);
}

#[test]
fn outside_a_git_repository_only_gitignore_files_count() {
    let root = tmpdir("plain");
    write(&root, ".gitignore", b"*.tmp\n");
    let r = call("gitignore_check", obj(vec![("root", s(root.to_string_lossy())), ("paths", strings(&["a.tmp"]))]));
    assert!(!r.is_error);
    assert!(r.summary.contains("Not a git repository"), "{}", r.summary);
    let got = r.structured.unwrap();
    assert!(!bool_of(get(&got, "repository").unwrap(), "git"));
    assert!(bool_of(&arr_of(&got, "results")[0], "ignored"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn git_version_selects_the_matching_rules() {
    // git 2.52 stopped letting `foo**/bar` match `foo/x/bar`
    let root = repo_with(&[(".gitignore", "foo**/bar\n"), ("foo/x/bar", "")]);
    let ask = |v: &str| {
        let got = ok(
            "gitignore_check",
            obj(vec![("root", s(root.to_string_lossy())), ("paths", strings(&["foo/x/bar"])), ("git_version", s(v))]),
        );
        bool_of(&arr_of(&got, "results")[0], "ignored")
    };
    assert!(ask("git version 2.43.0"));
    assert!(!ask("2.52.0"));
    let e = err("gitignore_check", obj(vec![("root", s(root.to_string_lossy())), ("paths", strings(&["a"])), ("git_version", s("latest"))]));
    assert!(e.contains("git_version"), "{e}");
    let _ = std::fs::remove_dir_all(&root);
}

// ---------------------------------------------------------------------------
// gitignore_whatif
// ---------------------------------------------------------------------------

fn snapshot(root: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let e = e.unwrap();
            let p = e.path();
            if e.file_type().unwrap().is_dir() {
                stack.push(p);
            } else {
                out.push((p.to_string_lossy().into_owned(), std::fs::read(&p).unwrap()));
            }
        }
    }
    out.sort();
    out
}

#[test]
fn whatif_writes_nothing_and_explains_dead_rules() {
    let root = repo_with(&[
        (".gitignore", "build/\n"),
        ("build/keep.txt", ""),
        ("build/out.o", ""),
        ("notes.md", ""),
        ("tracked.md", ""),
    ]);
    git(&root, &["add", "-f", "tracked.md"]);
    let before = snapshot(&root);
    let edits = arr(vec![
        obj(vec![("file", s(".gitignore")), ("append", s("!build/keep.txt\n*.md\n"))]),
        obj(vec![("file", s("docs/.gitignore")), ("append", s("*.pdf\n"))]),
    ]);
    let r = call("gitignore_whatif", obj(vec![("root", s(root.to_string_lossy())), ("edits", edits)]));
    assert!(!r.is_error, "{}", r.summary);
    assert_eq!(snapshot(&root), before, "nothing written");
    let got = r.structured.unwrap();
    let ni = arr_of(&got, "newly_ignored");
    assert_eq!(ni.len(), 1);
    assert_eq!(str_of(&ni[0], "path"), "notes.md");
    let tr = arr_of(&got, "tracked_unaffected");
    assert_eq!(str_of(&tr[0], "path"), "tracked.md");
    let dead = arr_of(&got, "rules_matching_nothing");
    assert_eq!(dead.len(), 2, "{}", mcpserve::json::to_string(&got));
    assert_eq!(str_of(&dead[0], "pattern"), "!build/keep.txt");
    assert!(str_of(&dead[0], "hint").contains("git never applies .gitignore:2"), "{}", str_of(&dead[0], "hint"));
    assert!(str_of(&dead[0], "hint").contains("`build/*`"));
    assert!(str_of(&dead[1], "hint").contains("does not exist"), "{}", str_of(&dead[1], "hint"));
    assert!(!bool_of(&arr_of(&got, "edits")[1], "directory_exists"));
    assert!(r.summary.contains("1 file would become ignored"), "{}", r.summary);
    assert!(r.summary.contains("the verdict of 1 tracked file changes too") && r.summary.contains("git rm --cached"), "{}", r.summary);

    // the fix it suggests works
    let fix = obj(vec![("file", s(".gitignore")), ("replace", s("build/*\n!build/keep.txt\n"))]);
    let got = ok("gitignore_whatif", obj(vec![("root", s(root.to_string_lossy())), ("edits", arr(vec![fix]))]));
    let inc = arr_of(&got, "newly_included");
    assert_eq!(inc.len(), 1);
    assert_eq!(str_of(&inc[0], "path"), "build");
    assert_eq!(arr_of(&inc[0], "sample"), [s("build/keep.txt")]);
    assert!(arr_of(&got, "rules_matching_nothing").is_empty());

    let e = err("gitignore_whatif", obj(vec![("root", s(root.to_string_lossy())), ("edits", arr(vec![obj(vec![("file", s("README.md")), ("append", s("x"))])]))]));
    assert!(e.contains("not an ignore file"), "{e}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn whatif_lists_are_limited_but_counts_are_not() {
    let root = repo_with(&[(".gitignore", "")]);
    for i in 0..30 {
        write(&root, &format!("f{i:02}.tmp"), b"");
    }
    let edit = obj(vec![("file", s(".gitignore")), ("append", s("*.tmp"))]);
    let got = ok("gitignore_whatif", obj(vec![("root", s(root.to_string_lossy())), ("edits", arr(vec![edit])), ("limit", n(10))]));
    assert_eq!(arr_of(&got, "newly_ignored").len(), 10);
    assert_eq!(num_of(get(&got, "counts").unwrap(), "newly_ignored_files"), 30);
    assert!(bool_of(&got, "truncated"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn whatif_skips_directories_excluded_before_and_after() {
    let root = repo_with(&[(".gitignore", "node_modules/\n")]);
    for i in 0..50 {
        write(&root, &format!("node_modules/p{i}/index.js"), b"");
    }
    write(&root, "a.log", b"");
    let edit = obj(vec![("file", s(".gitignore")), ("append", s("*.log\n"))]);
    let got = ok("gitignore_whatif", obj(vec![("root", s(root.to_string_lossy())), ("edits", arr(vec![edit]))]));
    let counts = get(&got, "counts").unwrap();
    assert_eq!(num_of(counts, "directories_skipped"), 1);
    assert!(num_of(counts, "entries_scanned") < 10, "node_modules was not entered");
    assert_eq!(num_of(counts, "newly_ignored_files"), 1);
    let _ = std::fs::remove_dir_all(&root);
}

// ---------------------------------------------------------------------------
// codeowners_lookup
// ---------------------------------------------------------------------------

#[test]
fn codeowners_search_order_is_githubs() {
    let root = tmpdir("co-order");
    write(&root, "docs/CODEOWNERS", b"* @docs-file\n");
    let ask = || {
        ok("codeowners_lookup", obj(vec![("root", s(root.to_string_lossy())), ("paths", strings(&["a.rs"]))]))
    };
    let got = ask();
    assert_eq!(get(&got, "file"), Some(&s("docs/CODEOWNERS")));
    write(&root, "CODEOWNERS", b"* @root-file\n");
    let got = ask();
    assert_eq!(get(&got, "file"), Some(&s("CODEOWNERS")));
    assert_eq!(arr_of(&got, "ignored_files"), [s("docs/CODEOWNERS")]);
    write(&root, ".github/CODEOWNERS", b"* @github-file\n");
    let got = ask();
    assert_eq!(get(&got, "file"), Some(&s(".github/CODEOWNERS")));
    assert_eq!(arr_of(&arr_of(&got, "results")[0], "owners"), [s("@github-file")]);
    assert_eq!(arr_of(&got, "ignored_files").len(), 2);
    assert!(matches!(&arr_of(&got, "warnings")[0], Json::String(w) if w.contains("GitHub uses .github/CODEOWNERS")));
    // an explicit file
    let got = ok(
        "codeowners_lookup",
        obj(vec![("root", s(root.to_string_lossy())), ("codeowners_path", s("docs/CODEOWNERS")), ("paths", strings(&["a.rs"]))]),
    );
    assert_eq!(arr_of(&arr_of(&got, "results")[0], "owners"), [s("@docs-file")]);
    // no file at all
    let empty = tmpdir("co-none");
    let r = call("codeowners_lookup", obj(vec![("root", s(empty.to_string_lossy())), ("paths", strings(&["a.rs"]))]));
    assert!(r.summary.contains("no CODEOWNERS file") || r.summary.contains("There is no CODEOWNERS file"), "{}", r.summary);
    assert_eq!(get(r.structured.as_ref().unwrap(), "file"), Some(&Json::Null));
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&empty);
}

#[test]
fn codeowners_last_match_wins_and_bad_lines_are_skipped() {
    let text = "*  @org/everyone\n/apps/*  @org/apps\n!apps/legacy @nobody\n[ab].md @x\n/apps/web/ @org/web\nsrc/*.rs\nlib/ someone\n";
    let got = ok(
        "codeowners_lookup",
        obj(vec![("codeowners_text", s(text)), ("paths", strings(&["apps/web/main.js", "apps/api/main.go", "apps/x.yml", "src/lib.rs", "./README.md"]))]),
    );
    let errors = arr_of(&got, "errors");
    assert_eq!(errors.iter().map(|e| num_of(e, "line")).collect::<Vec<_>>(), [3, 4]);
    assert_eq!(num_of(&got, "rules"), 5);
    assert!(arr_of(&got, "warnings").iter().any(|w| matches!(w, Json::String(w) if w.contains("\"someone\""))));
    let rs = arr_of(&got, "results");
    // the last match wins over an earlier, broader one
    assert_eq!(arr_of(&rs[0], "owners"), [s("@org/web")]);
    assert_eq!(num_of(get(&rs[0], "rule").unwrap(), "line"), 5);
    assert_eq!(arr_of(&rs[0], "overridden").iter().map(|o| num_of(o, "line")).collect::<Vec<_>>(), [1]);
    // `/apps/*` covers only direct children on GitHub
    assert_eq!(arr_of(&rs[1], "owners"), [s("@org/everyone")]);
    let div = get(&rs[1], "divergence").unwrap();
    assert_eq!(str_of(div, "kind"), "different_owner");
    assert_eq!(arr_of(div, "gitignore_owners"), [s("@org/apps")]);
    assert!(str_of(div, "note").contains("only the direct children"), "{}", str_of(div, "note"));
    assert_eq!(arr_of(&rs[2], "owners"), [s("@org/apps")]);
    // a matching line without owners makes the path unowned
    assert!(arr_of(&rs[3], "owners").is_empty());
    assert!(str_of(&rs[3], "explanation").contains("lists no owners"));
    assert_eq!(str_of(&rs[4], "path"), "README.md");
    let e = err("codeowners_lookup", obj(vec![("codeowners_text", s(text)), ("paths", strings(&["/abs"]))]));
    assert!(e.contains("repository-relative"), "{e}");
}

// ---------------------------------------------------------------------------
// editorconfig_resolve
// ---------------------------------------------------------------------------

#[test]
fn editorconfig_traces_each_property() {
    let outer = tmpdir("ec");
    write(&outer, ".editorconfig", b"root = true\n[*]\ncharset = utf-8\n");
    let root = outer.join("proj");
    write(&root, ".editorconfig", b"[*]\nindent_style = space\nindent_size = 2\n[Makefile]\nindent_style = tab\n");
    write(&root, "src/.editorconfig", b"[*.rs]\nindent_size = 4\n");
    let got = ok(
        "editorconfig_resolve",
        obj(vec![("root", s(root.to_string_lossy())), ("paths", strings(&["src/main.rs", "Makefile", "new/dir/file.txt"]))]),
    );
    let rs = arr_of(&got, "results");
    let props = |r: &Json| -> Vec<(String, String)> {
        let Some(Json::Object(p)) = get(r, "properties") else { panic!() };
        p.iter().map(|(k, v)| (k.clone(), match v { Json::String(v) => v.clone(), _ => panic!() })).collect()
    };
    let p0 = props(&rs[0]);
    assert!(p0.contains(&("indent_size".into(), "4".into())));
    assert!(p0.contains(&("charset".into(), "utf-8".into())), "read above the root, up to root = true");
    let files = arr_of(&rs[0], "files");
    assert_eq!(files.iter().map(|f| str_of(f, "file").to_string()).collect::<Vec<_>>()[..2], ["src/.editorconfig", ".editorconfig"]);
    assert!(bool_of(&files[2], "outside_root") && bool_of(&files[2], "root"));
    let trace = arr_of(&rs[0], "trace");
    let size = trace.iter().find(|t| str_of(t, "name") == "indent_size").unwrap();
    assert_eq!((str_of(size, "file"), str_of(size, "section")), ("src/.editorconfig", "*.rs"));
    let tw = trace.iter().find(|t| str_of(t, "name") == "tab_width").unwrap();
    assert!(bool_of(tw, "derived"));
    // Makefile: tabs, but indent_size still comes from [*]
    let p1 = props(&rs[1]);
    assert!(p1.contains(&("indent_style".into(), "tab".into())) && p1.contains(&("indent_size".into(), "2".into())));
    assert!(bool_of(&rs[2], "root_found"));
    let e = err("editorconfig_resolve", obj(vec![("root", s(root.to_string_lossy())), ("paths", strings(&["src/"]))]));
    assert!(e.contains("file path"), "{e}");
    let _ = std::fs::remove_dir_all(&outer);
}
