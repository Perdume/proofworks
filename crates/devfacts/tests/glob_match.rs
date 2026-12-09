//! glob_match: the traps its description names, file names and pattern
//! files, GitHub filters, its notes, limits and errors. The real programs'
//! recorded answers go through the tool in glob_match_oracle.rs.

mod common;
use common::*;

/// Per path: dialect id → (answer, line, pattern, excluded_parent).
fn verdicts(r: &Json) -> Vec<Vec<(String, String, Option<usize>, Option<String>, Option<String>)>> {
    arr_of(r, "results")
        .iter()
        .map(|res| {
            let mut v = Vec::new();
            for g in arr_of(res, "answers") {
                let line = match get(g, "line") {
                    Some(Json::Number(x)) => Some(*x as usize),
                    _ => None,
                };
                let opt = |k: &str| match get(g, k) {
                    Some(Json::String(x)) => Some(x.clone()),
                    _ => None,
                };
                for d in arr_of(g, "dialects") {
                    if let Json::String(id) = d {
                        v.push((id.clone(), str_of(g, "answer").to_string(), line, opt("pattern"), opt("excluded_parent")));
                    }
                }
            }
            v.sort();
            v
        })
        .collect()
}

fn answer_of(r: &Json, path: usize, dialect: &str) -> String {
    verdicts(r)[path].iter().find(|v| v.0 == dialect).unwrap_or_else(|| panic!("{dialect} answered")).1.clone()
}

fn line_of(r: &Json, path: usize, dialect: &str) -> Option<usize> {
    verdicts(r)[path].iter().find(|v| v.0 == dialect).unwrap().2
}

fn args(patterns: &[&str], paths: &[&str], dialects: &[&str]) -> Json {
    let mut a = vec![("patterns", strings(patterns)), ("paths", strings(paths))];
    if !dialects.is_empty() {
        a.push(("dialects", strings(dialects)));
    }
    obj(a)
}

fn notes(r: &Json) -> Vec<String> {
    arr_of(r, "notes").iter().map(|n| if let Json::String(t) = n { t.clone() } else { panic!() }).collect()
}

#[test]
fn the_traps_of_the_description() {
    // **/*.js matches a.js in minimatch but not in Python's fnmatch or Go
    let r = ok("glob_match", args(&["**/*.js"], &["a.js"], &["minimatch10", "fnmatch", "gopath", "gofilepath", "picomatch4"]));
    for (d, want) in [("minimatch10", "yes"), ("picomatch4", "yes"), ("fnmatch", "no"), ("gopath", "no"), ("gofilepath", "no")] {
        assert_eq!(answer_of(&r, 0, d), want, "{d}");
    }
    assert!(!bool_of(&arr_of(&r, "results")[0], "agree"));
    let sp = &arr_of(&r, "splits")[0];
    assert_eq!(arr_of(sp, "yes").len(), 2);
    assert_eq!(arr_of(sp, "no").len(), 3);
    let summary = call("glob_match", args(&["**/*.js"], &["a.js"], &["minimatch10", "fnmatch", "gopath", "gitignore"])).summary;
    assert_eq!(summary, "1 path × 4 dialects: the dialects disagree: `a.js` yes in minimatch10 and gitignore, no in fnmatch and gopath.");

    // a pattern with a slash is anchored in gitignore; without one it matches at any depth
    let r = ok("glob_match", args(&["doc/a.md"], &["doc/a.md", "x/doc/a.md"], &["gitignore"]));
    assert_eq!((answer_of(&r, 0, "gitignore"), answer_of(&r, 1, "gitignore")), ("yes".into(), "no".into()));
    let r = ok("glob_match", args(&["a.md"], &["x/doc/a.md"], &["gitignore"]));
    assert_eq!(answer_of(&r, 0, "gitignore"), "yes");

    // ! cannot re-include a file inside an excluded directory (git); BuildKit re-includes it
    let r = ok("glob_match", args(&["build/", "!build/keep.txt"], &["build/keep.txt"], &["gitignore", "dockerignore"]));
    let v = &verdicts(&r)[0];
    assert_eq!(v[0], ("dockerignore".into(), "no".into(), Some(2), Some("!build/keep.txt".into()), None));
    assert_eq!(v[1], ("gitignore".into(), "yes".into(), Some(1), Some("build/".into()), Some("build/".into())));

    // docs/* on GitHub CODEOWNERS owns no subdirectory (gitignore's docs/* reaches into it)
    let r = ok("glob_match", args(&["docs/*"], &["docs/a.md", "docs/x/a.md"], &["codeowners", "gitignore"]));
    assert_eq!(answer_of(&r, 0, "codeowners"), "yes");
    assert_eq!(answer_of(&r, 1, "codeowners"), "no");
    assert_eq!(answer_of(&r, 1, "gitignore"), "yes");

    // **/README.md matches xREADME.md in a GitHub paths filter, not in minimatch
    let r = ok("glob_match", args(&["**/README.md"], &["xREADME.md"], &["gha", "minimatch10"]));
    assert_eq!((answer_of(&r, 0, "gha"), answer_of(&r, 0, "minimatch10")), ("yes".into(), "no".into()));

    // picomatch reads [!a] as `!` or `a` unless posix is set (fast-glob, tinyglobby)
    let r = ok("glob_match", args(&["x[!a]"], &["xa", "x!", "xb"], &["picomatch4", "minimatch10"]));
    assert_eq!(answer_of(&r, 0, "picomatch4"), "yes");
    assert_eq!(answer_of(&r, 1, "picomatch4"), "yes");
    assert_eq!(answer_of(&r, 2, "picomatch4"), "no");
    assert_eq!(answer_of(&r, 0, "minimatch10"), "no");
    let mut a = args(&["x[!a]"], &["xa"], &["picomatch4"]);
    if let Json::Object(pairs) = &mut a {
        pairs.push(("options".into(), obj(vec![("posix", b(true))])));
    }
    assert_eq!(answer_of(&ok("glob_match", a), 0, "picomatch4"), "no");
    println!("documented: glob_match description traps (**/*.js, anchored slash, ! inside an excluded directory, CODEOWNERS docs/*, GitHub **/README.md, picomatch [!a])");
}

#[test]
fn every_dialect_by_default_in_display_order() {
    let r = ok("glob_match", args(&["*.js"], &["a.js"], &[]));
    let ids: Vec<String> = arr_of(&r, "dialects").iter().map(|d| str_of(d, "id").to_string()).collect();
    let table: Vec<String> = globdiff::TABLE.iter().map(|row| row.id.to_string()).collect();
    assert_eq!(ids, table);
    // the order given does not matter
    let r = ok("glob_match", args(&["*.js"], &["a.js"], &["gha", "bash", "minimatch9"]));
    let ids: Vec<&str> = arr_of(&r, "dialects").iter().map(|d| str_of(d, "id")).collect();
    assert_eq!(ids, ["minimatch9", "bash", "gha"]);
    for d in arr_of(&r, "dialects") {
        let rule = str_of(d, "list_rule");
        assert_eq!(rule == "last_match_wins", str_of(d, "id") == "gha");
    }
}

#[test]
fn a_gitignore_file_read_from_the_project() {
    let root = tmpdir("glob-gitignore");
    write(&root, ".gitignore", b"# build output\n\nbuild/\n*.log\n!keep.log\n!build/keep.txt\n");
    write(&root, "web/.gitignore", b"/dist\n");
    let a = |file: &str, paths: &[&str]| obj(vec![("file", s(file)), ("root", s(root.to_string_lossy())), ("paths", strings(paths))]);
    let r = ok("glob_match", a(".gitignore", &["build/keep.txt", "x.log", "keep.log", "src/a.c"]));
    let src = get(&r, "source").unwrap();
    assert_eq!(str_of(src, "file_dialect"), "gitignore");
    assert!(bool_of(src, "read_from_disk"));
    assert_eq!(num_of(src, "patterns"), 6);
    assert_eq!(arr_of(&r, "dialects").len(), 1, "the file name picks one dialect");
    assert_eq!(line_of(&r, 0, "gitignore"), Some(3));
    assert_eq!(line_of(&r, 1, "gitignore"), Some(4));
    assert_eq!((answer_of(&r, 2, "gitignore"), line_of(&r, 2, "gitignore")), ("no".into(), Some(5)));
    assert_eq!((answer_of(&r, 3, "gitignore"), line_of(&r, 3, "gitignore")), ("no".into(), None));
    let summary = call("glob_match", a(".gitignore", &["build/keep.txt", "x.log", "keep.log", "src/a.c"])).summary;
    assert_eq!(
        summary,
        "gitignore (git 2.56): 2 of 4 paths ignored: `build/keep.txt` (line 3 `build/`, inside `build/`) and `x.log` (line 4 `*.log`); not ignored: `keep.log` (line 5 `!keep.log`) and `src/a.c` (no pattern matches)."
    );
    // a nested file: paths are relative to its directory
    let r = ok("glob_match", a("web/.gitignore", &["dist/a.js", "src/dist"]));
    assert_eq!(str_of(get(&r, "source").unwrap(), "relative_to"), "web/ (the directory that holds the .gitignore)");
    assert_eq!((answer_of(&r, 0, "gitignore"), answer_of(&r, 1, "gitignore")), ("yes".into(), "no".into()));
    // other dialects read the same file's patterns, numbered by line
    let mut x = a(".gitignore", &["build/keep.txt"]);
    if let Json::Object(p) = &mut x {
        p.push(("dialects".into(), strings(&["gitignore", "dockerignore", "picomatch4"])));
    }
    let r = ok("glob_match", x);
    assert_eq!(line_of(&r, 0, "dockerignore"), Some(6), "BuildKit re-includes it with the last line");
    assert_eq!(answer_of(&r, 0, "dockerignore"), "no");
    let n = notes(&r);
    assert!(n.iter().any(|t| t == "picomatch4 and dockerignore read the lines that are not blank or # comments of the file, numbered by line."), "{n:?}");
    assert!(n.iter().any(|t| t.starts_with("picomatch4 take each pattern on its own")), "{n:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn codeowners_and_editorconfig_files() {
    let root = tmpdir("glob-files");
    write(&root, ".github/CODEOWNERS", b"# owners\n*.js @web\ndocs/* @docs\n/docs/api/\n");
    write(&root, ".editorconfig", b"root = true\n\n[*]\nindent_size = 2\n\n[*.md]\ntrim_trailing_whitespace = false\n\n[Makefile]\nindent_style = tab\n");
    let a = |file: &str, paths: &[&str]| obj(vec![("file", s(file)), ("root", s(root.to_string_lossy())), ("paths", strings(paths))]);
    let r = ok("glob_match", a(".github/CODEOWNERS", &["a.js", "docs/a.md", "docs/x/a.md", "docs/api/a.js"]));
    assert_eq!(str_of(get(&r, "source").unwrap(), "relative_to"), "the top of the repository");
    let v = verdicts(&r);
    assert_eq!(v[0][0], ("codeowners".into(), "yes".into(), Some(2), Some("*.js @web".into()), None));
    assert_eq!(v[1][0].2, Some(3));
    assert_eq!((v[2][0].1.as_str(), v[2][0].2), ("no", None), "docs/* owns no subdirectory");
    assert_eq!((v[3][0].1.as_str(), v[3][0].2), ("no", Some(4)), "a line without owners unowns");
    // inline patterns get an owner, so yes means matched
    let r = ok("glob_match", args(&["/docs/api/"], &["docs/api/a.js"], &["codeowners"]));
    assert_eq!(answer_of(&r, 0, "codeowners"), "yes");
    assert!(notes(&r)[0].starts_with("codeowners: each pattern was given an owner"));
    let r = ok("glob_match", args(&["docs a"], &["docs"], &["codeowners"]));
    assert_eq!(answer_of(&r, 0, "codeowners"), "not_modelled", "whitespace would make an owner");

    let r = ok("glob_match", a(".editorconfig", &["a.md", "src/Makefile", "a.py"]));
    assert_eq!(str_of(get(&r, "source").unwrap(), "file_dialect"), "editorconfig");
    // any section applies; the first matching section is reported
    assert_eq!((answer_of(&r, 0, "editorconfig"), line_of(&r, 0, "editorconfig")), ("yes".into(), Some(3)));
    let x = ok("glob_match", obj(vec![("file", s(".editorconfig")), ("root", s(root.to_string_lossy())), ("paths", strings(&["Makefile", "src/Makefile"])), ("dialects", strings(&["gitignore"]))]));
    assert_eq!(line_of(&x, 0, "gitignore"), Some(9), "[Makefile] is the last matching section name");
    // `*` as a .gitignore line excludes the directory src/ first
    assert_eq!(verdicts(&x)[1][0].4.as_deref(), Some("src/"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn dockerignore_by_file_name() {
    let root = tmpdir("glob-docker");
    write(&root, "web/Dockerfile.dockerignore", b"node_modules\n**/*.log\n!important.log\n");
    let r = ok(
        "glob_match",
        obj(vec![("file", s("web/Dockerfile.dockerignore")), ("root", s(root.to_string_lossy())), ("paths", strings(&["node_modules/x/y.js", "a/b.log", "important.log", "src/a.js"]))]),
    );
    assert!(str_of(get(&r, "source").unwrap(), "relative_to").starts_with("the build context"));
    let got: Vec<String> = (0..4).map(|k| answer_of(&r, k, "dockerignore")).collect();
    assert_eq!(got, ["yes", "yes", "no", "no"]);
    let v = verdicts(&r);
    assert_eq!(v[0][0].4.as_deref(), Some("node_modules/"), "decided by the excluded parent directory");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn github_filters_say_whether_the_workflow_runs() {
    let gh = |patterns: &[&str], paths: &[&str], filter: &str| {
        ok("glob_match", obj(vec![("patterns", strings(patterns)), ("paths", strings(paths)), ("github_filter", s(filter))]))
    };
    let runs = |r: &Json| -> Vec<Option<bool>> {
        arr_of(get(r, "github").unwrap(), "runs")
            .iter()
            .map(|x| match get(x, "runs") {
                Some(Json::Bool(v)) => Some(*v),
                _ => None,
            })
            .collect()
    };
    // one push with all its changed files
    let r = gh(&["sub-project/**", "!sub-project/docs/**"], &["sub-project/docs/a.md"], "paths");
    assert_eq!(runs(&r), [Some(false)]);
    assert_eq!(arr_of(&r, "dialects").len(), 1, "github_filter alone asks the gha dialect");
    let r = gh(&["sub-project/**", "!sub-project/docs/**"], &["sub-project/docs/a.md", "sub-project/src/a.rs"], "paths");
    assert_eq!(runs(&r), [Some(true)]);
    // paths-ignore: runs when some file is not ignored
    let r = gh(&["docs/**"], &["docs/a.md"], "paths-ignore");
    assert_eq!(runs(&r), [Some(false)]);
    assert!(str_of(&arr_of(&r, "dialects")[0], "yes_means").starts_with("ignored by paths-ignore"));
    // refs one by one
    let r = gh(&["main", "releases/**"], &["main", "releases/v1", "dev"], "branches");
    assert_eq!(runs(&r), [Some(true), Some(true), Some(false)]);
    let summary = call("glob_match", obj(vec![("patterns", strings(&["main", "releases/**"])), ("paths", strings(&["main", "releases/v1", "dev"])), ("github_filter", s("branches"))])).summary;
    assert!(summary.ends_with("GitHub Actions branches: runs for `main` and `releases/v1`; not for `dev`."), "{summary}");
    let r = gh(&["v*"], &["v1.2", "x"], "tags-ignore");
    assert_eq!(runs(&r), [Some(false), Some(true)]);
    // an empty list is no filter
    assert_eq!(runs(&gh(&[], &["a"], "paths")), [Some(true)]);
    // GitHub refuses the workflow
    let r = gh(&["a/***"], &["a/b"], "paths");
    let x = &arr_of(get(&r, "github").unwrap(), "runs")[0];
    assert!(matches!(get(x, "error"), Some(Json::String(_))));
    // a workflow file names the dialect; its YAML is not read
    let r = ok("glob_match", obj(vec![("file", s(".github/workflows/ci.yml")), ("patterns", strings(&["src/**"])), ("paths", strings(&["src/a"])), ("github_filter", s("paths"))]));
    assert_eq!(runs(&r), [Some(true)]);
    let e = err("glob_match", obj(vec![("file", s(".github/workflows/ci.yml")), ("paths", strings(&["src/a"]))]));
    assert!(e.contains("does not read YAML"), "{e}");
    let e = err("glob_match", obj(vec![("patterns", strings(&["a"])), ("paths", strings(&["a"])), ("dialects", strings(&["bash"])), ("github_filter", s("paths"))]));
    assert!(e.contains("needs the gha dialect"), "{e}");
    let e = err("glob_match", obj(vec![("file", s(".dockerignore")), ("patterns", strings(&["a"])), ("paths", strings(&["a"])), ("github_filter", s("paths")), ("dialects", strings(&["gha"]))]));
    assert!(e.contains("is for a workflow file"), "{e}");
}

#[test]
fn file_names_that_say_no_dialect() {
    for (file, hint) in [
        (".prettierignore", "node-ignore"),
        (".eslintignore", "node-ignore"),
        (".npmignore", "npm-packlist"),
        ("package.json", "npm-packlist"),
        (".containerignore", "dockerignore"),
        ("tsconfig.json", "TypeScript"),
        ("notes.txt", "known names"),
    ] {
        let e = err("glob_match", obj(vec![("file", s(file)), ("patterns", strings(&["a"])), ("paths", strings(&["a"]))]));
        assert!(e.contains(hint), "{file}: {e}");
    }
    // with dialects the file name does not matter
    let r = ok("glob_match", obj(vec![("file", s(".prettierignore")), ("patterns", strings(&["*.md"])), ("paths", strings(&["a.md"])), ("dialects", strings(&["gitignore"]))]));
    assert_eq!(answer_of(&r, 0, "gitignore"), "yes");
}

#[test]
fn options_notes_and_repeated_paths() {
    let mut a = args(&["*.JS"], &["a.js"], &["minimatch10", "fnmatch", "gitignore"]);
    if let Json::Object(p) = &mut a {
        p.push(("options".into(), obj(vec![("nocase", b(true)), ("dot", b(true))])));
    }
    let r = ok("glob_match", a);
    let ignored = |id: &str| -> Vec<String> {
        let d = arr_of(&r, "dialects").iter().find(|d| str_of(d, "id") == id).unwrap();
        arr_of(d, "options_ignored").iter().map(|x| if let Json::String(t) = x { t.clone() } else { panic!() }).collect()
    };
    assert_eq!(ignored("minimatch10"), Vec::<String>::new());
    assert_eq!(ignored("fnmatch"), ["dot", "nocase"]);
    assert_eq!(ignored("gitignore"), ["dot"]);
    assert_eq!((answer_of(&r, 0, "minimatch10"), answer_of(&r, 0, "fnmatch")), ("yes".into(), "no".into()));
    // a trailing slash marks a directory for the tree walkers only
    let r = ok("glob_match", args(&["build"], &["build/"], &["gitignore", "minimatch10"]));
    assert!(notes(&r).iter().any(|n| n.starts_with("A trailing / marks a directory for bash, gitignore, pyglob and dockerignore; minimatch10 match")));
    assert_eq!(answer_of(&r, 0, "gitignore"), "yes");
    let mut a = args(&["build/"], &["build"], &["gitignore"]);
    if let Json::Object(p) = &mut a {
        p.push(("options".into(), obj(vec![("dir", b(true))])));
    }
    assert_eq!(answer_of(&ok("glob_match", a), 0, "gitignore"), "yes");
    // a repeated path is answered once, the same way
    let r = ok("glob_match", args(&["*.c", "!b.c"], &["b.c", "a.c", "b.c"], &[]));
    assert_eq!(verdicts(&r)[0], verdicts(&r)[2]);
    let c = get(&r, "counts").unwrap();
    assert_eq!(num_of(c, "paths"), 3);
    assert_eq!(num_of(c, "agree") + num_of(c, "differ"), 3);
    for sp in arr_of(&r, "splits") {
        let ps: Vec<&Json> = arr_of(sp, "paths").iter().collect();
        assert_eq!(num_of(sp, "paths_total"), ps.len());
    }
}

#[test]
fn costly_patterns_are_declined_quickly() {
    let start = std::time::Instant::now();
    let long = format!("{}/{}", "a".repeat(200), "a".repeat(200));
    let r = ok("glob_match", args(&["*a*a*a*a*a*a*a*a*a*b"], &[long.as_str()], &[]));
    let v = &verdicts(&r)[0];
    for d in ["editorconfig", "pathlib313", "fullmatch", "codeowners"] {
        let x = v.iter().find(|x| x.0 == d).unwrap();
        assert_eq!(x.1, "not_modelled", "{d}");
    }
    let text = mcpserve::json::to_string(&r);
    assert!(text.contains("not run: a pattern with 10 `*` against a path of 401 characters"), "{text}");
    let deep = format!("{}c", "a/".repeat(60));
    let r = ok("glob_match", args(&["**/**/**/**/**/**/**/**/b"], &[deep.as_str()], &["gitignore", "pyglob", "minimatch10"]));
    assert_eq!(answer_of(&r, 0, "gitignore"), "not_modelled");
    assert_eq!(answer_of(&r, 0, "minimatch10"), "no");
    assert!(start.elapsed() < std::time::Duration::from_secs(10), "declined in {:?}", start.elapsed());
    // ordinary patterns on long paths still run
    let path = format!("{}/src/components/Button/Button.test.tsx", "packages/web-app".repeat(8));
    let r = ok("glob_match", args(&["**/src/**/*.test.{ts,tsx}", "src/**/__tests__/**/*.*"], &[path.as_str()], &[]));
    assert!(!mcpserve::json::to_string(&r).contains("not run:"));
    println!("contract: glob_match declines backtracking blow-ups ({:?} for both calls) and runs ordinary long paths", start.elapsed());
}

#[test]
fn arguments_and_limits() {
    let e = err("glob_match", obj(vec![("paths", strings(&["a"]))]));
    assert!(e.contains("give patterns, or a file"), "{e}");
    let e = err("glob_match", obj(vec![("patterns", strings(&["a"])), ("paths", strings(&[]))]));
    assert!(e.contains("minItems"), "{e}");
    let e = err("glob_match", obj(vec![("patterns", strings(&["a"])), ("paths", strings(&["a"])), ("dialects", strings(&["glob"]))]));
    assert!(e.contains("enum") || e.contains("one of"), "{e}");
    let patterns: Vec<String> = (0..100).map(|k| format!("p{k}")).collect();
    let paths: Vec<String> = (0..600).map(|k| format!("f{k}")).collect();
    let e = err(
        "glob_match",
        obj(vec![("patterns", arr(patterns.iter().map(|p| s(p.as_str())).collect())), ("paths", arr(paths.iter().map(|p| s(p.as_str())).collect()))]),
    );
    assert!(e.contains("100 patterns × 600 paths is 60000 pairs"), "{e}");
}

#[test]
fn files_cannot_leave_the_root() {
    let root = tmpdir("glob-escape");
    let outside = tmpdir("glob-escape-outside");
    write(&outside, ".gitignore", b"*\n");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
    let outside_abs = outside.join(".gitignore").to_string_lossy().into_owned();
    for bad in ["../x/.gitignore", "a/../../.gitignore", outside_abs.as_str(), "link/.gitignore"] {
        if bad.starts_with("link") && cfg!(not(unix)) {
            continue;
        }
        let e = err("glob_match", obj(vec![("file", s(bad)), ("root", s(root.to_string_lossy())), ("paths", strings(&["a"]))]));
        assert!(e.contains("root") || e.contains(".."), "{bad}: {e}");
    }
    let e = err("glob_match", obj(vec![("file", s(".gitignore")), ("root", s(root.to_string_lossy())), ("paths", strings(&["a"]))]));
    assert!(e.contains("no such file"), "{e}");
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&outside);
}
