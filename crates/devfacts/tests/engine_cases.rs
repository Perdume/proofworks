//! The engines' recorded conformance cases, replayed through the tools.
//!
//! - ignorespec `spec/cases/` (answers recorded from `git check-ignore -v`,
//!   git 2.56.1 and, for `legacy/`, git 2.43.0): each case becomes a working
//!   tree on disk with its .gitignore files, `.git/info/exclude` and
//!   `core.excludesFile`, and `gitignore_check` must report the recorded rule
//!   for every file and directory.
//! - ecfg's corpus (the EditorConfig Python core v0.17.1): the .editorconfig
//!   files are written to disk and `editorconfig_resolve` must find them by
//!   walking up from the target and give the recorded properties.
//! - codeowners' corpus (hmarr/codeowners for GitHub, codeowners-utils for
//!   the gitignore reading): `codeowners_lookup` must give the recorded owners
//!   in both dialects.

mod common;
use common::*;
use ignorespec::case::{Case, EXCLUDES_FILE, INFO_EXCLUDE};
use std::path::Path;

#[path = "../../ecfg/tests/corpus.rs"]
mod ec_corpus;
#[path = "../../codeowners/tests/corpus.rs"]
mod co_corpus;

const CASE_FILES: &[(&str, &str)] = &[
    ("flat.txt", include_str!("../../ignorespec/spec/cases/flat.txt")),
    ("hier.txt", include_str!("../../ignorespec/spec/cases/hier.txt")),
    ("icase.txt", include_str!("../../ignorespec/spec/cases/icase.txt")),
    ("prefix.txt", include_str!("../../ignorespec/spec/cases/prefix.txt")),
    ("findings.txt", include_str!("../../ignorespec/spec/cases/findings.txt")),
    ("legacy/flat-git-2.43.txt", include_str!("../../ignorespec/spec/cases/legacy/flat-git-2.43.txt")),
    ("legacy/prefix-git-2.43.txt", include_str!("../../ignorespec/spec/cases/legacy/prefix-git-2.43.txt")),
];

/// Paths the tool can take: UTF-8, no `.git` component.
fn usable(p: &[u8]) -> Option<String> {
    let t = std::str::from_utf8(p).ok()?;
    if t.split('/').any(|c| c.is_empty() || c == "." || c == ".." || c.eq_ignore_ascii_case(".git")) {
        return None;
    }
    Some(t.to_string())
}

/// Lay a case out on disk. None when it cannot be (a name that is both a
/// file and a directory, bytes a path cannot hold).
fn materialize(case: &Case, root: &Path) -> Option<()> {
    std::fs::create_dir_all(root.join(".git/info")).ok()?;
    let mut config = String::from("[core]\n");
    config.push_str(&format!("\tignoreCase = {}\n", case.ignore_case));
    // keep the user's global excludes file out of the case
    let mut excludes = root.join(".git/no-excludes-file").to_string_lossy().into_owned();
    for (name, contents) in &case.files {
        if name == INFO_EXCLUDE {
            std::fs::write(root.join(".git/info/exclude"), contents).ok()?;
        } else if name == EXCLUDES_FILE {
            let p = root.join(".git/excludes-file");
            std::fs::write(&p, contents).ok()?;
            excludes = p.to_string_lossy().into_owned();
        } else {
            let rel = usable(name.as_bytes())?;
            let p = root.join(&rel);
            std::fs::create_dir_all(p.parent()?).ok()?;
            std::fs::write(&p, contents).ok()?;
        }
    }
    config.push_str(&format!("\texcludesFile = {excludes}\n"));
    std::fs::write(root.join(".git/config"), config).ok()?;
    for f in &case.tree {
        let rel = usable(f)?;
        let p = root.join(&rel);
        if p.exists() {
            continue;
        }
        std::fs::create_dir_all(p.parent()?).ok()?;
        std::fs::write(&p, b"").ok()?;
    }
    Some(())
}

#[test]
fn ignorespec_cases_through_gitignore_check() {
    let mut cases_run = 0;
    let mut skipped = 0;
    let mut paths_checked = 0;
    let mut matched = 0;
    let mut failures: Vec<String> = Vec::new();
    for (file, text) in CASE_FILES {
        let legacy = file.starts_with("legacy/");
        for case in Case::parse_many(text).unwrap() {
            let Some(expect) = &case.expect else { continue };
            let universe = case.universe();
            let paths: Option<Vec<(String, bool)>> = universe.iter().map(|(p, d)| usable(p).map(|p| (p, *d))).collect();
            let Some(paths) = paths else {
                skipped += 1;
                continue;
            };
            let root = tmpdir("ig-case");
            if materialize(&case, &root).is_none() {
                skipped += 1;
                let _ = std::fs::remove_dir_all(&root);
                continue;
            }
            // what each on-disk path is must agree with the case
            if paths.iter().any(|(p, d)| root.join(p).is_dir() != *d) {
                skipped += 1;
                let _ = std::fs::remove_dir_all(&root);
                continue;
            }
            let mut args = vec![
                ("root", s(root.to_string_lossy())),
                ("paths", arr(paths.iter().map(|(p, d)| s(if *d { format!("{p}/") } else { p.clone() })).collect())),
            ];
            if legacy || case.before_2_52 {
                args.push(("git_version", s("2.43.0")));
            }
            let got = ok("gitignore_check", obj(args));
            for ((p, d), r) in paths.iter().zip(arr_of(&got, "results")) {
                let want = expect.iter().find(|e| e.path == p.as_bytes() && e.is_dir == *d);
                let want = want.map(|e| (e.source.clone(), e.line as usize, String::from_utf8_lossy(&e.pattern).into_owned()));
                let got_rule = match get(r, "decided_by").unwrap() {
                    Json::Null => None,
                    m => Some((str_of(m, "source").to_string(), num_of(m, "line"), str_of(m, "pattern").to_string())),
                };
                // git reports core.excludesFile by its configured path
                let excludes = root.join(".git/excludes-file").to_string_lossy().into_owned();
                let got_rule = got_rule.map(|(src, l, pat)| (if src == excludes { EXCLUDES_FILE.to_string() } else { src }, l, pat));
                if got_rule != want {
                    failures.push(format!("{file} {}: {p}{}: git {want:?}, tool {got_rule:?}", case.id, if *d { "/" } else { "" }));
                }
                matched += want.is_some() as usize;
                paths_checked += 1;
            }
            cases_run += 1;
            let _ = std::fs::remove_dir_all(&root);
        }
    }
    assert!(failures.is_empty(), "{} mismatches:\n{}", failures.len(), failures[..failures.len().min(20)].join("\n"));
    assert!(cases_run > 2000, "only {cases_run} cases ran ({skipped} skipped)");
    println!(
        "oracle: gitignore_check == recorded git answers on {cases_run} ignorespec cases on disk ({paths_checked} paths, {matched} matched by a rule; {skipped} cases skipped: names a file system cannot hold)"
    );
}

#[test]
fn ecfg_corpus_through_editorconfig_resolve() {
    // A fixed directory name, so that which cases depend on the directory
    // names above them (see below) does not change from run to run.
    let base = std::env::temp_dir().join("devfacts-ec-corpus");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let base = std::fs::canonicalize(&base).unwrap();
    let mut run = 0;
    let mut skipped = 0;
    let mut prefix_sensitive = 0;
    let mut props = 0;
    for (k, case) in ec_corpus::CORPUS.iter().enumerate() {
        // only cases whose walk ends at a root = true file inside the case:
        // above it the real file system would add files the corpus lacks
        let files: Vec<ecfg::EcFile> = case
            .configs
            .iter()
            .map(|(p, t)| ecfg::EcFile { path: p.to_string(), text: t.to_string() })
            .collect();
        if ecfg::resolve_traced(case.target, &files).root.is_none() {
            skipped += 1;
            continue;
        }
        let Some(rest) = case.target.strip_prefix("/tmp/ecbase/") else {
            skipped += 1;
            continue;
        };
        let case_dir = base.join(format!("k{k}"));
        let map = |p: &str| case_dir.join(p.strip_prefix("/tmp/ecbase/").unwrap());
        // The reference core matches a pattern without `/` as `**/pattern`
        // against the whole absolute path, so a pattern ending in `**` can
        // match the names of directories above the case. Skip the cases whose
        // recorded answer depends on the recorded /tmp/ecbase prefix.
        let moved: Vec<ecfg::EcFile> = files
            .iter()
            .map(|f| ecfg::EcFile { path: map(&f.path).to_string_lossy().into_owned(), text: f.text.clone() })
            .collect();
        if ecfg::resolve(&map(case.target).to_string_lossy(), &moved) != ecfg::resolve(case.target, &files) {
            prefix_sensitive += 1;
            continue;
        }
        for (p, t) in case.configs {
            let path = map(p);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, t).unwrap();
        }
        let got = ok(
            "editorconfig_resolve",
            obj(vec![("root", s(case_dir.to_string_lossy())), ("paths", strings(&[rest]))]),
        );
        let r = &arr_of(&got, "results")[0];
        let Some(Json::Object(pairs)) = get(r, "properties") else { panic!() };
        let mut got_props: Vec<(String, String)> =
            pairs.iter().map(|(k, v)| (k.clone(), match v { Json::String(v) => v.clone(), _ => panic!() })).collect();
        got_props.sort();
        let mut want: Vec<(String, String)> = case.expected.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        want.sort();
        assert_eq!(got_props, want, "{}", case.label);
        assert!(bool_of(r, "root_found"), "{}", case.label);
        props += want.len();
        run += 1;
    }
    let _ = std::fs::remove_dir_all(&base);
    assert!(run > 500, "only {run} cases");
    println!(
        "oracle: editorconfig_resolve == EditorConfig Python core on {run} ecfg corpus cases walked on disk ({props} properties; skipped: {skipped} without root = true, {prefix_sensitive} whose answer depends on the recorded directory names)"
    );
}

#[test]
fn codeowners_corpus_through_codeowners_lookup() {
    let mut cases = 0;
    let mut divergent = 0;
    for suite in co_corpus::SUITES {
        let paths: Vec<&str> = suite.cases.iter().map(|c| c.0).collect();
        for chunk in (0..paths.len()).collect::<Vec<_>>().chunks(1000) {
            let got = ok(
                "codeowners_lookup",
                obj(vec![("codeowners_text", s(suite.text)), ("paths", strings(&chunk.iter().map(|&i| paths[i]).collect::<Vec<_>>()))]),
            );
            assert!(arr_of(&got, "errors").is_empty(), "{}", suite.label);
            for (&i, r) in chunk.iter().zip(arr_of(&got, "results")) {
                let (path, gh, gi) = suite.cases[i];
                let owners: Vec<&str> = arr_of(r, "owners").iter().map(|o| match o { Json::String(o) => o.as_str(), _ => panic!() }).collect();
                assert_eq!(owners.join(","), gh, "{} {path}: GitHub owners", suite.label);
                let div = get(r, "divergence").unwrap();
                let gi_owners = match div {
                    Json::Null => owners.join(","),
                    d => {
                        divergent += 1;
                        arr_of(d, "gitignore_owners").iter().map(|o| match o { Json::String(o) => o.as_str(), _ => panic!() }).collect::<Vec<_>>().join(",")
                    }
                };
                assert_eq!(gi_owners, gi, "{} {path}: gitignore-dialect owners", suite.label);
                cases += 1;
            }
        }
    }
    assert!(cases > 5000 && divergent > 300);
    println!(
        "oracle: codeowners_lookup == hmarr/codeowners (GitHub) and codeowners-utils (gitignore) on {cases} recorded cases in {} CODEOWNERS files ({divergent} divergent)",
        co_corpus::SUITES.len()
    );
}
