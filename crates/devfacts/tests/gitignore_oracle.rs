//! Oracle: the gitignore tools against the git installed on this machine.
//!
//! Random working trees with nested .gitignore files, .git/info/exclude and
//! tracked files. `gitignore_check` must give, for every file and directory
//! and for paths that do not exist, the rule `git check-ignore -v -n
//! --no-index` reports and the tracked state `git ls-files` reports.
//! `gitignore_whatif` must predict exactly the untracked files whose
//! `git ls-files -o -i --exclude-standard` membership an edit changes (git
//! run on a copy with the edit written to disk) and the tracked files whose
//! rule verdict changes.

mod common;
use common::*;
use std::collections::BTreeSet;
use std::path::Path;

/// Defaults of the quick gate; `make verify-full` raises them and picks a
/// fresh seed through DEVFACTS_ORACLE_{SEED,REPOS,EDITS}.
fn knob(name: &str, default: u64) -> u64 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

const NAMES: &[&str] = &[
    "a", "b", "c", "src", "build", "lib", "x.o", "y.c", "keep.txt", "app.log", "d e", "#h", "!b", "CAPS", "node_modules",
    "dist", "foo.bar", "k.o", "out",
];

const PATTERNS: &[&str] = &[
    "*.o", "build/", "!build/keep.txt", "*.log", "!app.log", "/a", "a/", "**/c", "src/**/*.c", "d*", "!d e", "*.[oc]",
    "x?o", "\\#h", "\\!b", "lib/*", "!lib/keep.txt", "b/**", "**/keep.txt", "CAPS", "dist", "/node_modules/", "foo.*",
    "!*.bar", "a/**/b", "build/*", "!build/x.o", "# comment", "", "  ", "*.txt ", "y.c\\ ", "src/", "!src/", "out/",
    "!out/k.o", "/b/c", "**/", "!keep.txt", "*", "!*/", "c/",
];

struct Tree {
    files: Vec<String>,
    dirs: BTreeSet<String>,
}

fn gen_tree(rng: &mut Rng, root: &Path) -> Tree {
    let mut files: Vec<String> = Vec::new();
    let mut dirs: BTreeSet<String> = BTreeSet::new();
    let count = 6 + rng.below(14);
    for _ in 0..count {
        let depth = 1 + rng.below(3);
        let parts: Vec<&str> = (0..depth).map(|_| *rng.pick(NAMES)).collect();
        let path = parts.join("/");
        // no file where a directory is, or the reverse
        let clash = (1..parts.len()).any(|k| files.contains(&parts[..k].join("/"))) || dirs.contains(&path) || files.contains(&path);
        if clash {
            continue;
        }
        for k in 1..parts.len() {
            dirs.insert(parts[..k].join("/"));
        }
        write(root, &path, b"x\n");
        files.push(path);
    }
    files.sort();
    Tree { files, dirs }
}

/// Between `min` and `min + spread - 1` lines from PATTERNS.
fn gen_patterns(rng: &mut Rng, min: usize, spread: usize) -> String {
    let k = min + rng.below(spread);
    let mut t = String::new();
    for _ in 0..k {
        t.push_str(rng.pick(PATTERNS));
        t.push('\n');
    }
    t
}

/// (source, line, pattern) per path, from `git check-ignore -v -n --no-index -z`.
fn git_rules(dir: &Path, paths: &[String]) -> Vec<Option<(String, usize, String)>> {
    let mut input = Vec::new();
    for p in paths {
        input.extend_from_slice(p.as_bytes());
        input.push(0);
    }
    let out = git_in(dir, &["check-ignore", "-v", "-n", "--no-index", "-z", "--stdin"], Some(&input));
    let fields: Vec<&[u8]> = out.split(|&c| c == 0).collect();
    let mut res = Vec::new();
    for chunk in fields.chunks(4) {
        if chunk.len() < 4 {
            break;
        }
        if chunk[0].is_empty() {
            res.push(None);
        } else {
            res.push(Some((
                String::from_utf8_lossy(chunk[0]).into_owned(),
                String::from_utf8_lossy(chunk[1]).parse().unwrap(),
                String::from_utf8_lossy(chunk[2]).into_owned(),
            )));
        }
    }
    assert_eq!(res.len(), paths.len(), "check-ignore answered every path");
    res
}

fn tracked_files(dir: &Path) -> BTreeSet<String> {
    let out = git(dir, &["ls-files", "-z"]);
    out.split(|&c| c == 0).filter(|p| !p.is_empty()).map(|p| String::from_utf8_lossy(p).into_owned()).collect()
}

fn ignored_untracked(dir: &Path) -> BTreeSet<String> {
    let out = git(dir, &["ls-files", "-z", "-o", "-i", "--exclude-standard"]);
    out.split(|&c| c == 0).filter(|p| !p.is_empty()).map(|p| String::from_utf8_lossy(p).into_owned()).collect()
}

fn build_repo(rng: &mut Rng) -> (std::path::PathBuf, Tree) {
    let root = tmpdir("gi-oracle");
    git(&root, &["init", "-q"]);
    let tree = gen_tree(rng, &root);
    write(&root, ".gitignore", gen_patterns(rng, 2, 6).as_bytes());
    let dirs: Vec<String> = tree.dirs.iter().cloned().collect();
    for _ in 0..rng.below(3) {
        if dirs.is_empty() {
            break;
        }
        let d = rng.pick(&dirs).clone();
        write(&root, &format!("{d}/.gitignore"), gen_patterns(rng, 1, 4).as_bytes());
    }
    if rng.chance(30) {
        write(&root, ".git/info/exclude", gen_patterns(rng, 1, 2).as_bytes());
    }
    let to_track: Vec<&str> = tree.files.iter().filter(|_| rng.chance(25)).map(|s| s.as_str()).collect();
    if !to_track.is_empty() {
        let mut args = vec!["add", "-f", "--"];
        args.extend(to_track);
        git(&root, &args);
    }
    (root, tree)
}

#[test]
fn gitignore_check_matches_git() {
    let version = git_version();
    let seed = knob("DEVFACTS_ORACLE_SEED", 20261209);
    let repos = knob("DEVFACTS_ORACLE_REPOS", 60) as usize;
    let mut rng = Rng::new(seed);
    let (mut paths_checked, mut ignored, mut tracked_seen, mut unreachable_seen) = (0, 0, 0, 0);
    for _ in 0..repos {
        let (root, tree) = build_repo(&mut rng);
        let mut paths: Vec<String> = tree.files.clone();
        paths.extend(tree.dirs.iter().map(|d| format!("{d}/")));
        paths.push("nope/x.o".into());
        paths.push("build/new.txt".into());
        // git check-ignore matches "dir/" literally (`build/*` matches the
        // argument "build/"); without the slash it looks the type up on
        // disk and answers for the directory itself, as git status does.
        let bare: Vec<String> = paths.iter().map(|p| p.trim_end_matches('/').to_string()).collect();
        let want = git_rules(&root, &bare);
        let tracked = tracked_files(&root);
        let got = ok(
            "gitignore_check",
            obj(vec![
                ("root", s(root.to_string_lossy())),
                ("paths", arr(paths.iter().map(s).collect())),
                ("git_version", s(&version)),
            ]),
        );
        let results = arr_of(&got, "results");
        assert_eq!(results.len(), paths.len());
        for ((p, w), r) in paths.iter().zip(&want).zip(results) {
            let ctx = format!("{} in {}", p, root.display());
            let decided = get(r, "decided_by").unwrap();
            let got_rule = match decided {
                Json::Null => None,
                d => Some((str_of(d, "source").to_string(), num_of(d, "line"), str_of(d, "pattern").to_string())),
            };
            assert_eq!(&got_rule, w, "rule for {ctx}");
            let rule_ignores = w.as_ref().is_some_and(|(_, _, pat)| !pat.starts_with('!'));
            assert_eq!(bool_of(r, "rule_ignores"), rule_ignores, "verdict for {ctx}");
            let is_dir = p.ends_with('/');
            let name = p.trim_end_matches('/');
            let want_tracked = if is_dir {
                tracked.iter().any(|t| t.starts_with(&format!("{name}/")))
            } else {
                tracked.contains(name)
            };
            assert_eq!(bool_of(r, "tracked"), want_tracked, "tracked for {ctx}");
            assert_eq!(bool_of(r, "ignored"), rule_ignores && !want_tracked, "ignored for {ctx}");
            assert_eq!(bool_of(r, "is_dir"), is_dir, "is_dir for {ctx}");
            paths_checked += 1;
            ignored += bool_of(r, "ignored") as usize;
            tracked_seen += want_tracked as usize;
            unreachable_seen += !arr_of(r, "unreachable").is_empty() as usize;
        }
        let _ = std::fs::remove_dir_all(&root);
    }
    assert!(ignored > 100 && tracked_seen > 50 && unreachable_seen > 5, "the generator exercises the traps");
    println!(
        "oracle: gitignore_check == {version} check-ignore -v --no-index + ls-files on {paths_checked} paths in {repos} repositories (seed {seed}) ({ignored} ignored, {tracked_seen} tracked, {unreachable_seen} with unreachable rules)"
    );
}

#[test]
fn gitignore_whatif_matches_git() {
    let version = git_version();
    let seed = knob("DEVFACTS_ORACLE_SEED", 20261209);
    let edits_n = knob("DEVFACTS_ORACLE_EDITS", 200) as usize;
    let mut rng = Rng::new(seed ^ 0x5eed);
    let (mut edits, mut changed_files, mut tracked_changes, mut dir_entries) = (0, 0, 0, 0);
    for _ in 0..edits_n {
        let (root, tree) = build_repo(&mut rng);
        // the proposed edit
        let dirs: Vec<String> = tree.dirs.iter().cloned().collect();
        let file = match rng.below(5) {
            0 | 1 => ".gitignore".to_string(),
            2 if !dirs.is_empty() => format!("{}/.gitignore", rng.pick(&dirs)),
            3 => ".git/info/exclude".to_string(),
            _ => "zz/.gitignore".to_string(),
        };
        let replace = rng.chance(35);
        let text = gen_patterns(&mut rng, 1, 4);
        let edit = obj(vec![("file", s(&file)), (if replace { "replace" } else { "append" }, s(&text))]);
        // git on a copy with the edit on disk
        let copy = tmpdir("gi-oracle-after");
        std::fs::remove_dir(&copy).unwrap();
        let st = std::process::Command::new("cp").arg("-a").arg(&root).arg(&copy).status().unwrap();
        assert!(st.success());
        let target = copy.join(&file);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        let mut contents = if replace { Vec::new() } else { std::fs::read(&target).unwrap_or_default() };
        if !contents.is_empty() && !contents.ends_with(b"\n") {
            contents.push(b'\n');
        }
        contents.extend_from_slice(text.as_bytes());
        std::fs::write(&target, &contents).unwrap();

        let before = ignored_untracked(&root);
        let after = ignored_untracked(&copy);
        // a .gitignore the edit creates is not in the tree the tool walks
        let edited = if root.join(&file).exists() { String::new() } else { file.clone() };
        let newly_ignored: BTreeSet<&String> = after.difference(&before).filter(|p| **p != edited).collect();
        let newly_included: BTreeSet<&String> = before.difference(&after).filter(|p| **p != edited).collect();
        let tracked: Vec<String> = tracked_files(&root).into_iter().collect();
        let rb = git_rules(&root, &tracked);
        let ra = git_rules(&copy, &tracked);
        let neg = |r: &Option<(String, usize, String)>| r.as_ref().is_some_and(|(_, _, p)| !p.starts_with('!'));
        let want_tracked: BTreeSet<&String> =
            tracked.iter().zip(rb.iter().zip(&ra)).filter(|(_, (b, a))| neg(b) != neg(a)).map(|(p, _)| p).collect();

        let got = ok(
            "gitignore_whatif",
            obj(vec![
                ("root", s(root.to_string_lossy())),
                ("edits", arr(vec![edit])),
                ("limit", n(1000)),
                ("git_version", s(&version)),
            ]),
        );
        let ctx = format!("edit {file} {} {text:?} in {}", if replace { "replace" } else { "append" }, root.display());
        assert!(bool_of(&got, "complete") && !bool_of(&got, "truncated"), "{ctx}");
        let counts = get(&got, "counts").unwrap();
        assert_eq!(num_of(counts, "newly_ignored_files"), newly_ignored.len(), "newly ignored count, {ctx}: want {newly_ignored:?}\n{}", mcpserve::json::to_string(&got));
        assert_eq!(num_of(counts, "newly_included_files"), newly_included.len(), "newly included count, {ctx}: want {newly_included:?}\n{}", mcpserve::json::to_string(&got));
        for (key, want) in [("newly_ignored", &newly_ignored), ("newly_included", &newly_included)] {
            let mut total = 0;
            for e in arr_of(&got, key) {
                let p = str_of(e, "path");
                if bool_of(e, "is_dir") {
                    dir_entries += 1;
                    let sample = arr_of(e, "sample");
                    assert!(!sample.is_empty(), "{ctx}: {p}");
                    for x in sample {
                        let Json::String(x) = x else { panic!() };
                        assert!(x.starts_with(&format!("{p}/")) && want.contains(x), "{key}: {x} under {p}, {ctx}");
                    }
                } else {
                    assert!(want.contains(&p.to_string()), "{key}: {p} is not in git's answer {want:?}, {ctx}");
                }
                total += num_of(e, "files");
            }
            assert_eq!(total, want.len(), "{key} total, {ctx}");
        }
        let got_tracked: BTreeSet<String> =
            arr_of(&got, "tracked_unaffected").iter().map(|e| str_of(e, "path").to_string()).collect();
        let want_tracked: BTreeSet<String> = want_tracked.into_iter().cloned().collect();
        assert_eq!(got_tracked, want_tracked, "tracked files whose verdict changes, {ctx}");
        edits += 1;
        changed_files += newly_ignored.len() + newly_included.len();
        tracked_changes += got_tracked.len();
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&copy);
    }
    assert!(changed_files > 100 && tracked_changes > 5 && dir_entries > 3, "the generator exercises the traps: {changed_files} {tracked_changes} {dir_entries}");
    println!(
        "oracle: gitignore_whatif == {version} ls-files -o -i on a copy with the edit written, {edits} edits (seed {seed}) ({changed_files} files change verdict, {tracked_changes} tracked files, {dir_entries} directory entries)"
    );
}
