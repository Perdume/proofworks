//! lockfile_diff: the engine's oracle corpus through the tool, and the git,
//! file and text modes, discovery, confinement and the read-only promise.
//!
//! Oracles behind the corpus (crates/lockdiff/tests/data, research/lockdiff):
//! the change lists between 36 lockfile pairs (package-lock.json written by
//! npm 6, 8 and 12, yarn.lock by yarn 1 and Yarn 3/4, pnpm-lock.yaml by pnpm
//! 7-12, and projects moved between them) were computed with npm's own
//! node-semver (changes.tsv), and each of 33 tampered lockfiles raises
//! exactly its signals (signals/cases.tsv). Here every pair goes through
//! `tools/call` as two texts and, when both sides are one kind of lockfile,
//! as a revision against the working tree and as two revisions, and must give
//! the same changes, the same signals and exactly what the engine reports.

mod common;
use common::*;
use std::collections::BTreeMap;
use std::path::Path;

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../lockdiff/tests/data");

fn data(rel: &str) -> Vec<u8> {
    std::fs::read(format!("{DATA}/{rel}")).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

fn text(rel: &str) -> String {
    String::from_utf8(data(rel)).unwrap()
}

fn root_arg(d: &Path) -> (&'static str, Json) {
    ("root", s(d.to_str().unwrap()))
}

/// A git repository with an identity and no signing, so commits work anywhere.
fn repo(tag: &str) -> std::path::PathBuf {
    let d = tmpdir(tag);
    git(&d, &["init", "-q", "-b", "main"]);
    git(&d, &["config", "user.name", "devfacts test"]);
    git(&d, &["config", "user.email", "test@example.invalid"]);
    git(&d, &["config", "commit.gpgsign", "false"]);
    d
}

fn commit(d: &Path, message: &str) -> String {
    git(d, &["add", "-A"]);
    git(d, &["commit", "-q", "--allow-empty", "-m", message]);
    String::from_utf8(git(d, &["rev-parse", "HEAD"])).unwrap().trim().to_string()
}

/// `pair kind name from to level breaking`, sorted, as changes.tsv writes them.
fn change_rows(id: &str, v: &Json) -> Vec<String> {
    let opt = |c: &Json, k: &str| match get(c, k) {
        Some(Json::String(x)) => x.clone(),
        _ => String::new(),
    };
    let mut rows: Vec<String> = arr_of(v, "changes")
        .iter()
        .map(|c| {
            [
                id.to_string(),
                opt(c, "kind"),
                opt(c, "name"),
                opt(c, "from"),
                opt(c, "to"),
                opt(c, "level"),
                bool_of(c, "breaking").to_string(),
            ]
            .join("\t")
        })
        .collect();
    rows.sort();
    rows
}

fn signal_kinds(v: &Json) -> Vec<String> {
    arr_of(v, "signals").iter().map(|x| str_of(x, "kind").to_string()).collect()
}

/// The tool's report equals the engine's, field by field.
fn same_as_engine(what: &str, v: &Json, before: &[u8], after: &[u8]) {
    same_as_engine_named(what, v, "package-lock.json", before, after)
}

fn same_as_engine_named(what: &str, v: &Json, name: &str, before: &[u8], after: &[u8]) {
    same_as_engine_sides(what, v, (name, before), (name, after))
}

/// The same, for two files the engine is told different names for (a project
/// moved from one package manager to another).
fn same_as_engine_sides(what: &str, v: &Json, before: (&str, &[u8]), after: (&str, &[u8])) {
    let a = lockdiff::parse_named(before.0, before.1).unwrap();
    let b = lockdiff::parse_named(after.0, after.1).unwrap();
    let r = lockdiff::diff(&a, &b);
    assert_eq!(num_of(v, "changes_total"), r.changes.len(), "{what}");
    let names: Vec<String> = arr_of(v, "changes").iter().map(|c| str_of(c, "name").to_string()).collect();
    let want: Vec<String> = r.changes.iter().take(names.len()).map(|c| c.name.clone()).collect();
    assert_eq!(names, want, "{what}: change order");
    let sigs: Vec<(String, String, String)> = arr_of(v, "signals")
        .iter()
        .map(|x| (str_of(x, "kind").into(), str_of(x, "name").into(), str_of(x, "id").into()))
        .collect();
    let want: Vec<(String, String, String)> =
        r.signals.iter().map(|x| (x.kind.name().into(), x.name.clone(), x.id.clone())).collect();
    assert_eq!(sigs, want, "{what}: signals");
    let counts = get(v, "counts").unwrap();
    let c = &r.counts;
    for (k, want) in [
        ("added", c.added),
        ("removed", c.removed),
        ("major", c.major),
        ("minor", c.minor),
        ("patch", c.patch),
        ("prerelease", c.prerelease),
        ("breaking", c.breaking),
        ("downgraded", c.downgraded),
        ("changed", c.changed),
    ] {
        assert_eq!(num_of(counts, k), want, "{what}: counts.{k}");
    }
    assert_eq!(num_of(get(v, "before").unwrap(), "packages"), c.packages_before, "{what}");
    assert_eq!(num_of(get(v, "after").unwrap(), "packages"), c.packages_after, "{what}");
    assert_eq!(bool_of(v, "records_direct"), r.records_direct, "{what}");
}

/// A lockfile named in changes.tsv or signals/cases.tsv: `basic-v3` (npm),
/// `yarn/basic-yarn1` or a path such as `signals/yarn1-new-host.lock`, as the
/// path under tests/data and the file name its package manager writes.
fn fixture(name: &str) -> (String, &'static str) {
    let rel = match name.split_once('/') {
        None => format!("npm/{name}.json"),
        Some((_, file)) if file.contains('.') => name.to_string(),
        Some(("yarn", _)) => format!("{name}.lock"),
        Some(("pnpm", _)) => format!("{name}.yaml"),
        Some(_) => format!("{name}.json"),
    };
    let file = if rel.ends_with(".lock") {
        "yarn.lock"
    } else if rel.ends_with(".yaml") {
        "pnpm-lock.yaml"
    } else {
        "package-lock.json"
    };
    (rel, file)
}

/// The fixture pairs of research/lockdiff/gen.py (CHANGE_PAIRS): npm's
/// format transitions, upgrade and project switches, then yarn and pnpm
/// upgrades and lockfile versions, then projects moved between package
/// managers. A pair whose change list is empty has no line in changes.tsv.
const PAIRS: [&str; 36] = [
    "basic-v1>basic-v2",
    "basic-v2>basic-v3",
    "basic-v1>basic-v3",
    "basic-old-v3>basic-v3",
    "basic-v3>basic-old-v3",
    "basic-v1>basic-old-v3",
    "sources-v1>sources-v3",
    "sources-v2>sources-v3",
    "workspaces-v1>workspaces-v3",
    "workspaces-v2>workspaces-v3",
    "peers-v1>peers-v3",
    "peers-v2>peers-v3",
    "basic-v3>sources-v3",
    "sources-v3>workspaces-v3",
    "workspaces-v3>peers-v3",
    "peers-v3>basic-old-v3",
    "basic-v1>workspaces-v1",
    "sources-v2>peers-v2",
    "yarn/basic-old-yarn1>yarn/basic-yarn1",
    "yarn/basic-old-berry3>yarn/basic-berry3",
    "yarn/basic-old-berry4>yarn/basic-berry4",
    "yarn/basic-berry3>yarn/basic-berry4",
    "yarn/workspaces-yarn1>yarn/workspaces-berry4",
    "yarn/sources-berry3>yarn/sources-berry4",
    "pnpm/basic-old-pnpm8>pnpm/basic-pnpm8",
    "pnpm/basic-old-pnpm10>pnpm/basic-pnpm10",
    "pnpm/basic-pnpm7>pnpm/basic-pnpm12",
    "pnpm/peers-pnpm8>pnpm/peers-pnpm10",
    "pnpm/workspaces-pnpm7>pnpm/workspaces-pnpm10",
    "pnpm/sources-pnpm8>pnpm/sources-pnpm10",
    "npm/basic-v3>yarn/basic-yarn1",
    "yarn/basic-yarn1>pnpm/basic-pnpm10",
    "pnpm/basic-pnpm10>yarn/basic-berry4",
    "npm/peers-v3>pnpm/peers-pnpm10",
    "npm/sources-v3>yarn/sources-berry4",
    "yarn/workspaces-berry4>pnpm/workspaces-pnpm10",
];

#[test]
fn changes_equal_node_semver_in_every_mode() {
    let mut want: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in text("changes.tsv").lines().filter(|l| !l.starts_with('#')) {
        let id = line.split('\t').next().unwrap();
        assert!(PAIRS.contains(&id), "changes.tsv has pair {id} that this test does not know");
        want.entry(id.to_string()).or_default().push(line.to_string());
    }
    let d = repo("lock-oracle");
    let mut compared = 0;
    let mut calls = 0;
    let mut by_kind: BTreeMap<&str, usize> = BTreeMap::new();
    for id in PAIRS {
        let (b, a) = id.split_once('>').unwrap();
        let ((b_rel, b_file), (a_rel, a_file)) = (fixture(b), fixture(a));
        let (before, after) = (data(&b_rel), data(&a_rel));
        let mut w = want.get(id).cloned().unwrap_or_default();
        w.sort();

        // two texts
        let v = ok(
            "lockfile_diff",
            obj(vec![
                ("before", s(String::from_utf8(before.clone()).unwrap())),
                ("after", s(String::from_utf8(after.clone()).unwrap())),
                ("top", n(0)),
            ]),
        );
        assert_eq!(change_rows(id, &v), w, "{id} (texts): change list differs from node-semver's");
        same_as_engine_sides(id, &v, (b_file, &before), (a_file, &after));
        compared += w.len();
        calls += 1;
        *by_kind.entry(if b_file == a_file { b_file } else { "across package managers" }).or_default() += 1;
        if b_file != a_file {
            continue; // one path at two revisions is one kind of lockfile
        }

        // a revision against the working tree, and two revisions
        for f in ["package-lock.json", "yarn.lock", "pnpm-lock.yaml"] {
            let _ = std::fs::remove_file(d.join(f));
        }
        write(&d, b_file, &before);
        let c1 = commit(&d, b);
        write(&d, a_file, &after);
        let wt = ok("lockfile_diff", obj(vec![root_arg(&d), ("path", s(a_file)), ("top", n(0))]));
        let c2 = commit(&d, a);
        let revs = ok(
            "lockfile_diff",
            obj(vec![root_arg(&d), ("base_ref", s(&c1)), ("head_ref", s(&c2)), ("top", n(0))]),
        );
        for (mode, r) in [("working tree", &wt), ("revisions", &revs)] {
            assert_eq!(change_rows(id, r), w, "{id} ({mode}): change list differs from node-semver's");
            same_as_engine_named(id, r, a_file, &before, &after);
            assert_eq!(get(r, "path"), Some(&s(a_file)));
        }
        assert_eq!(str_of(get(&revs, "before").unwrap(), "commit"), c1);
        assert_eq!(str_of(get(&revs, "after").unwrap(), "commit"), c2);
        calls += 2;
    }
    assert!(compared >= 200, "only {compared} changes compared");
    println!(
        "oracle: lockfile_diff = node-semver change lists (research/lockdiff/changes.js) on {} lockfile pairs {by_kind:?}, \
         {compared} changes, as texts and, for one kind of lockfile, against the working tree and between two commits ({calls} calls, each equal to the lockdiff engine)",
        PAIRS.len()
    );
}

#[test]
fn every_attack_raises_exactly_its_signals() {
    let d = repo("lock-attacks");
    let mut n_cases = 0;
    let mut kinds = std::collections::BTreeSet::new();
    let mut per_file: BTreeMap<&str, usize> = BTreeMap::new();
    for line in text("signals/cases.tsv").lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        let (case, before_name, want) = (f[0], f[1], f[2]);
        let ((after_rel, file), (before_rel, before_file)) = (fixture(case), fixture(before_name));
        assert_eq!(file, before_file, "{case}: an attack edits one kind of lockfile");
        let (before, after) = (data(&before_rel), data(&after_rel));
        // the PR shape: base branch, then the tampered commit checked out
        for f in ["package-lock.json", "yarn.lock", "pnpm-lock.yaml"] {
            let _ = std::fs::remove_file(d.join(f));
        }
        write(&d, file, &before);
        let base = commit(&d, "base");
        write(&d, file, &after);
        commit(&d, case);
        let v = ok("lockfile_diff", obj(vec![root_arg(&d), ("base_ref", s(&base)), ("top", n(0))]));
        assert_eq!(get(&v, "path"), Some(&s(file)), "{case}");
        assert_eq!(signal_kinds(&v).join(","), want, "{case}");
        same_as_engine_named(case, &v, file, &before, &after);
        *per_file.entry(file).or_default() += 1;
        let worst = arr_of(&v, "signals").iter().map(|x| str_of(x, "severity")).min_by_key(|sev| match *sev {
            "high" => 0,
            "medium" => 1,
            _ => 2,
        });
        assert_eq!(get(&v, "max_severity"), Some(&worst.map_or(Json::Null, s)), "{case}");
        // the summary names the first signal, so the model sees it without the details
        let r = call("lockfile_diff", obj(vec![root_arg(&d), ("base_ref", s(&base))]));
        let first = want.split(',').next().unwrap();
        assert!(r.summary.contains(first), "{case}: {}", r.summary);
        if worst == Some("high") {
            assert!(r.summary.contains("do not merge until"), "{case}: {}", r.summary);
        }
        kinds.extend(signal_kinds(&v));
        n_cases += 1;
    }
    assert!(n_cases >= 33, "only {n_cases} attacks in signals/cases.tsv");
    assert_eq!(per_file.len(), 3, "attacks on package-lock.json, yarn.lock and pnpm-lock.yaml: {per_file:?}");
    assert_eq!(kinds.len(), lockdiff::SignalKind::ALL.len(), "every signal kind is raised by some case: {kinds:?}");
    println!(
        "oracle: lockfile_diff raises exactly the signals of all {n_cases} tampered lockfiles {per_file:?} (research/lockdiff/attacks.py), all {} kinds, through git",
        kinds.len()
    );
}

// ---------------------------------------------------------------------------
// modes and discovery
// ---------------------------------------------------------------------------

#[test]
fn discovery_finds_the_one_changed_lockfile() {
    let d = repo("lock-find");
    write(&d, "package-lock.json", &data("npm/basic-old-v3.json"));
    write(&d, "web/package-lock.json", &data("npm/peers-v3.json"));
    write(&d, "Gemfile.lock", b"GEM\n  specs:\n");
    write(&d, "README.md", b"x\n");
    let base = commit(&d, "base");
    git(&d, &["checkout", "-q", "-b", "pr"]);

    // nothing uncommitted yet
    let e = err("lockfile_diff", obj(vec![root_arg(&d)]));
    assert!(e.contains("no lockfile changed between HEAD and the working tree"), "{e}");
    assert!(e.contains("pass base_ref"), "{e}");

    // an uncommitted change to one lockfile and to a Ruby lockfile
    write(&d, "package-lock.json", &data("npm/basic-v3.json"));
    write(&d, "Gemfile.lock", b"GEM\n  specs:\n    rake (13.2.1)\n");
    write(&d, "README.md", b"y\n");
    let v = ok("lockfile_diff", obj(vec![root_arg(&d)]));
    assert_eq!(str_of(&v, "path"), "package-lock.json");
    assert_eq!(str_of(get(&v, "before").unwrap(), "source"), "HEAD:package-lock.json");
    assert_eq!(str_of(get(&v, "after").unwrap(), "source"), "package-lock.json");
    let notes = arr_of(&v, "notes");
    assert!(
        notes.iter().any(|t| matches!(t, Json::String(t) if t.contains("this build does not read: Gemfile.lock"))),
        "{notes:?}"
    );

    // committed: only with base_ref
    commit(&d, "upgrade");
    let e = err("lockfile_diff", obj(vec![root_arg(&d)]));
    assert!(e.contains("no lockfile changed"), "{e}");
    let v = ok("lockfile_diff", obj(vec![root_arg(&d), ("base_ref", s("main"))]));
    assert_eq!(str_of(&v, "path"), "package-lock.json");
    assert_eq!(str_of(get(&v, "before").unwrap(), "commit"), base);

    // two lockfiles changed: the tool asks which
    write(&d, "web/package-lock.json", &data("npm/peers-v2.json"));
    let e = err("lockfile_diff", obj(vec![root_arg(&d), ("base_ref", s("main"))]));
    assert!(e.contains("2 lockfiles changed") && e.contains("package-lock.json, web/package-lock.json"), "{e}");
    let v = ok("lockfile_diff", obj(vec![root_arg(&d), ("base_ref", s("main")), ("path", s("web/package-lock.json"))]));
    assert_eq!(str_of(&v, "path"), "web/package-lock.json");

    // the root is a subdirectory of the repository: paths are relative to it
    let sub = d.join("web");
    let v = ok("lockfile_diff", obj(vec![root_arg(&sub), ("base_ref", s("main"))]));
    assert_eq!(str_of(&v, "path"), "package-lock.json");
    assert_eq!(str_of(get(&v, "before").unwrap(), "label"), "npm lockfile v3");
    assert_eq!(str_of(get(&v, "after").unwrap(), "label"), "npm lockfile v2");

    // only a lockfile of another format changed
    git(&d, &["checkout", "-q", "--", "web/package-lock.json"]);
    git(&d, &["reset", "-q", "--hard", &base]);
    write(&d, "Gemfile.lock", b"GEM\n  specs:\n    rake (13.2.0)\n");
    let e = err("lockfile_diff", obj(vec![root_arg(&d)]));
    assert!(e.contains("only Gemfile.lock changed") && e.contains("package manager's own tools"), "{e}");
}

#[test]
fn new_and_deleted_lockfiles() {
    let d = repo("lock-new");
    write(&d, "package.json", b"{}\n");
    let c0 = commit(&d, "no lockfile");
    write(&d, "package-lock.json", &data("npm/basic-v3.json"));
    let v = ok("lockfile_diff", obj(vec![root_arg(&d), ("path", s("package-lock.json"))]));
    assert!(!bool_of(get(&v, "before").unwrap(), "exists"));
    assert!(bool_of(get(&v, "after").unwrap(), "exists"));
    assert_eq!(num_of(get(&v, "counts").unwrap(), "removed"), 0);
    assert!(num_of(get(&v, "counts").unwrap(), "added") > 5);
    assert!(matches!(&arr_of(&v, "notes")[0], Json::String(t) if t.contains("the lockfile is new")));
    // untracked, so discovery (git diff) does not see it; path does
    let c1 = commit(&d, "lockfile");
    let v = ok("lockfile_diff", obj(vec![root_arg(&d), ("base_ref", s(&c0))]));
    assert_eq!(str_of(&v, "path"), "package-lock.json");

    std::fs::remove_file(d.join("package-lock.json")).unwrap();
    let v = ok("lockfile_diff", obj(vec![root_arg(&d), ("path", s("package-lock.json"))]));
    assert!(!bool_of(get(&v, "after").unwrap(), "exists"));
    assert_eq!(num_of(get(&v, "counts").unwrap(), "added"), 0);
    assert!(num_of(get(&v, "counts").unwrap(), "removed") > 5);
    assert!(matches!(&arr_of(&v, "notes")[0], Json::String(t) if t.contains("the lockfile is deleted")));
    let v = ok("lockfile_diff", obj(vec![root_arg(&d), ("base_ref", s(&c1))]));
    assert_eq!(str_of(&v, "path"), "package-lock.json");

    let e = err("lockfile_diff", obj(vec![root_arg(&d), ("path", s("package-lock.json")), ("base_ref", s(&c0))]));
    assert!(e.contains("exists neither at"), "{e}");
}

#[test]
fn merge_base_and_a_base_that_moved_on() {
    let d = repo("lock-mb");
    write(&d, "package-lock.json", &data("npm/basic-old-v3.json"));
    commit(&d, "base");
    git(&d, &["checkout", "-q", "-b", "pr"]);
    write(&d, "package-lock.json", &data("npm/basic-v3.json"));
    commit(&d, "pr: upgrade");
    // main moves on: the lockfile gains a workspace layout there
    git(&d, &["checkout", "-q", "main"]);
    write(&d, "package-lock.json", &data("npm/sources-v3.json"));
    commit(&d, "main: other change");
    git(&d, &["checkout", "-q", "pr"]);

    let plain = call("lockfile_diff", obj(vec![root_arg(&d), ("base_ref", s("main"))]));
    let v = plain.structured.clone().unwrap();
    assert!(
        arr_of(&v, "notes").iter().any(|t| matches!(t, Json::String(t) if t.contains("main is not an ancestor of HEAD"))),
        "{:?}",
        arr_of(&v, "notes")
    );
    assert!(plain.summary.contains("not an ancestor"), "{}", plain.summary);

    let v = ok("lockfile_diff", obj(vec![root_arg(&d), ("base_ref", s("main")), ("merge_base", b(true)), ("top", n(0))]));
    assert_eq!(str_of(get(&v, "before").unwrap(), "ref"), "main...HEAD");
    assert!(arr_of(&v, "notes").is_empty(), "{:?}", arr_of(&v, "notes"));
    // exactly the PR's own change: basic-old -> basic
    let mut rows = change_rows("x", &v);
    let mut want: Vec<String> = text("changes.tsv")
        .lines()
        .filter(|l| l.starts_with("basic-old-v3>basic-v3\t"))
        .map(|l| l.replacen("basic-old-v3>basic-v3", "x", 1))
        .collect();
    want.sort();
    rows.sort();
    assert_eq!(rows, want);

    // two revisions with a merge base
    let v = ok(
        "lockfile_diff",
        obj(vec![root_arg(&d), ("base_ref", s("main")), ("head_ref", s("pr")), ("merge_base", b(true)), ("top", n(0))]),
    );
    assert_eq!(str_of(get(&v, "before").unwrap(), "ref"), "main...pr");
    assert_eq!(change_rows("x", &v), want);
}

#[test]
fn two_files_and_two_texts() {
    let d = tmpdir("lock-files");
    write(&d, "old/package-lock.json", &data("npm/basic-old-v3.json"));
    write(&d, "package-lock.json", &data("npm/basic-v3.json"));
    let v = ok(
        "lockfile_diff",
        obj(vec![root_arg(&d), ("before_path", s("old/package-lock.json")), ("path", s("package-lock.json"))]),
    );
    assert_eq!(str_of(get(&v, "before").unwrap(), "source"), "old/package-lock.json");
    assert_eq!(get(get(&v, "before").unwrap(), "commit"), Some(&Json::Null));
    same_as_engine("files", &v, &data("npm/basic-old-v3.json"), &data("npm/basic-v3.json"));
    let r = call(
        "lockfile_diff",
        obj(vec![root_arg(&d), ("before_path", s("old/package-lock.json")), ("path", s("package-lock.json"))]),
    );
    assert!(r.summary.starts_with("package-lock.json, old/package-lock.json -> package-lock.json: npm lockfile v3"), "{}", r.summary);
    assert!(r.summary.contains("Direct: chalk 3.0.0 -> 4.1.2 (major)"), "{}", r.summary);

    // same bytes
    let same = text("npm/basic-v3.json");
    let r = call("lockfile_diff", obj(vec![("before", s(&same)), ("after", s(&same))]));
    assert!(r.summary.contains("identical bytes on both sides"), "{}", r.summary);
    let v = r.structured.unwrap();
    assert!(bool_of(&v, "identical"));
    assert_eq!(num_of(&v, "changes_total"), 0);

    // top limits the list, not the total
    let v = ok(
        "lockfile_diff",
        obj(vec![("before", s(text("npm/basic-v3.json"))), ("after", s(text("npm/sources-v3.json"))), ("top", n(3))]),
    );
    assert_eq!(arr_of(&v, "changes").len(), 3);
    assert!(num_of(&v, "changes_total") > 20);
    let v = ok(
        "lockfile_diff",
        obj(vec![("before", s(text("npm/basic-v3.json"))), ("after", s(text("npm/sources-v3.json")))]),
    );
    assert_eq!(arr_of(&v, "changes").len(), 20);

    // format given
    let v = ok(
        "lockfile_diff",
        obj(vec![("before", s(text("npm/basic-v1.json"))), ("after", s(text("npm/basic-v3.json"))), ("format", s("npm"))]),
    );
    assert_eq!(str_of(get(&v, "before").unwrap(), "label"), "npm lockfile v1");
    assert!(!bool_of(&v, "identical"));
}

#[test]
fn argument_errors_say_what_to_send() {
    let lock = text("npm/basic-v3.json");
    let e = err("lockfile_diff", obj(vec![("before", s(&lock))]));
    assert!(e.contains("give both before and after"), "{e}");
    let e = err("lockfile_diff", obj(vec![("before", s(&lock)), ("after", s(&lock)), ("path", s("package-lock.json"))]));
    assert!(e.contains("do not combine them with path"), "{e}");
    let e = err("lockfile_diff", obj(vec![("before", s(&lock)), ("after", s(&lock)), ("base_ref", s("HEAD"))]));
    assert!(e.contains("do not combine them with base_ref"), "{e}");
    let d = tmpdir("lock-args");
    let e = err("lockfile_diff", obj(vec![root_arg(&d), ("before_path", s("a.json"))]));
    assert!(e.contains("before_path needs path"), "{e}");
    let e = err(
        "lockfile_diff",
        obj(vec![root_arg(&d), ("before_path", s("a.json")), ("path", s("b.json")), ("head_ref", s("HEAD"))]),
    );
    assert!(e.contains("do not combine it with head_ref"), "{e}");
    let e = err("lockfile_diff", obj(vec![("format", s("no-such-format")), ("before", s(&lock)), ("after", s(&lock))]));
    assert!(e.contains("format"), "{e}");
    let e = err("lockfile_diff", obj(vec![("top", n(MAX_TOP + 1))]));
    assert!(e.contains("top"), "{e}");
    // not JSON / not a lockfile / conflict markers: the side is named
    let e = err("lockfile_diff", obj(vec![("before", s(&lock)), ("after", s("{\"lockfileVersion\": 3, "))]));
    assert!(e.starts_with("after: "), "{e}");
    let conflicted = format!("<<<<<<< HEAD\n{lock}=======\n{lock}>>>>>>> pr\n");
    let e = err("lockfile_diff", obj(vec![("before", s(&lock)), ("after", s(conflicted))]));
    assert!(e.starts_with("after: ") && e.contains("conflict"), "{e}");
}

const MAX_TOP: usize = devfacts::tools::lockfile::MAX_TOP;

#[test]
fn git_problems_are_explained() {
    // not a repository
    let d = tmpdir("lock-nogit");
    write(&d, "package-lock.json", &data("npm/basic-v3.json"));
    let e = err("lockfile_diff", obj(vec![root_arg(&d), ("path", s("package-lock.json"))]));
    assert!(e.contains("is not in a git repository") && e.contains("before_path"), "{e}");

    // no commit yet
    let d = repo("lock-empty");
    write(&d, "package-lock.json", &data("npm/basic-v3.json"));
    let e = err("lockfile_diff", obj(vec![root_arg(&d), ("path", s("package-lock.json"))]));
    assert!(e.contains("no commit yet"), "{e}");

    commit(&d, "one");
    // unknown revision, and revisions that would be options
    let e = err("lockfile_diff", obj(vec![root_arg(&d), ("base_ref", s("origin/main"))]));
    assert!(e.contains("\"origin/main\" is not a commit") && e.contains("git fetch"), "{e}");
    for bad in ["--output=/tmp/devfacts-pwned", "-p", "--all"] {
        let e = err("lockfile_diff", obj(vec![root_arg(&d), ("base_ref", s(bad))]));
        assert!(e.contains("cannot start with '-'"), "{bad}: {e}");
        let e = err("lockfile_diff", obj(vec![root_arg(&d), ("head_ref", s(bad))]));
        assert!(e.contains("cannot start with '-'"), "{bad}: {e}");
    }
    assert!(!Path::new("/tmp/devfacts-pwned").exists());
    let e = err("lockfile_diff", obj(vec![root_arg(&d), ("base_ref", s("HEAD main"))]));
    assert!(e.contains("not a revision name"), "{e}");
    // a directory at the revision
    std::fs::create_dir_all(d.join("dir")).unwrap();
    write(&d, "dir/x", b"x");
    commit(&d, "dir");
    let e = err(
        "lockfile_diff",
        obj(vec![root_arg(&d), ("path", s("dir")), ("base_ref", s("HEAD")), ("head_ref", s("HEAD"))]),
    );
    assert!(e.contains("not a file") || e.contains("directory"), "{e}");
}

#[test]
fn paths_stay_inside_the_root() {
    let d = repo("lock-root");
    write(&d, "package-lock.json", &data("npm/basic-v3.json"));
    commit(&d, "one");
    for bad in ["../package-lock.json", "/etc/passwd", "x/../../package-lock.json"] {
        let e = err("lockfile_diff", obj(vec![root_arg(&d), ("path", s(bad))]));
        assert!(e.contains("'..' is not allowed") || e.contains("outside the root"), "{bad}: {e}");
        let e = err(
            "lockfile_diff",
            obj(vec![root_arg(&d), ("before_path", s(bad)), ("path", s("package-lock.json"))]),
        );
        assert!(e.contains("'..' is not allowed") || e.contains("outside the root"), "{bad}: {e}");
    }
    #[cfg(unix)]
    {
        let outside = tmpdir("lock-outside");
        write(&outside, "package-lock.json", &data("npm/basic-v1.json"));
        std::os::unix::fs::symlink(&outside, d.join("out")).unwrap();
        let e = err("lockfile_diff", obj(vec![root_arg(&d), ("path", s("out/package-lock.json"))]));
        assert!(e.contains("leads out of the root"), "{e}");
    }
    let e = err("lockfile_diff", obj(vec![root_arg(&d), ("path", s("."))]));
    assert!(e.contains("not a directory"), "{e}");
}

#[test]
fn too_large_is_refused_not_read() {
    let d = tmpdir("lock-big");
    let f = std::fs::File::create(d.join("package-lock.json")).unwrap();
    f.set_len(devfacts::tools::lockfile::MAX_LOCK_BYTES + 1).unwrap();
    write(&d, "old.json", &data("npm/basic-v3.json"));
    let e = err("lockfile_diff", obj(vec![root_arg(&d), ("before_path", s("old.json")), ("path", s("package-lock.json"))]));
    assert!(e.contains("more than the"), "{e}");
}

#[test]
fn writes_nothing() {
    let d = repo("lock-ro");
    write(&d, "package-lock.json", &data("npm/basic-old-v3.json"));
    commit(&d, "base");
    write(&d, "package-lock.json", &data("npm/basic-v3.json"));
    // make the index stat information stale, so a refresh would want to write it
    let lock = d.join("package-lock.json");
    let f = std::fs::File::options().append(true).open(&lock).unwrap();
    f.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(5)).unwrap();
    drop(f);
    let snapshot = |d: &Path| {
        let mut files = Vec::new();
        let mut stack = vec![d.to_path_buf()];
        while let Some(dir) = stack.pop() {
            for e in std::fs::read_dir(&dir).unwrap() {
                let e = e.unwrap();
                let m = e.metadata().unwrap();
                if m.is_dir() {
                    stack.push(e.path());
                } else {
                    files.push((e.path(), m.len(), m.modified().unwrap(), std::fs::read(e.path()).unwrap()));
                }
            }
        }
        files.sort();
        files
    };
    let before = snapshot(&d);
    for args in [
        obj(vec![root_arg(&d)]),
        obj(vec![root_arg(&d), ("path", s("package-lock.json"))]),
        obj(vec![root_arg(&d), ("base_ref", s("HEAD")), ("merge_base", b(true))]),
        obj(vec![root_arg(&d), ("base_ref", s("HEAD")), ("head_ref", s("HEAD")), ("path", s("package-lock.json"))]),
    ] {
        call("lockfile_diff", args);
    }
    assert!(before == snapshot(&d), "lockfile_diff changed a file in the repository or .git");
    println!("contract: lockfile_diff leaves every file of the work tree and .git as it was");
}

#[test]
fn every_lockfile_name_of_the_engine_is_found() {
    // the tool takes its formats from the engine: a name lockdiff reads is
    // found by discovery and never listed as unread
    let d = repo("lock-names");
    let names: Vec<&str> = lockdiff::format::FORMATS.iter().flat_map(|f| f.file_names.iter().copied()).collect();
    for (i, name) in names.iter().enumerate() {
        let rel = if *name == ".package-lock.json" { "node_modules/.package-lock.json".to_string() } else { format!("p{i}/{name}") };
        write(&d, &rel, &data("npm/basic-old-v3.json"));
    }
    write(&d, "node_modules/left-pad/package-lock.json", b"{}");
    commit(&d, "base");
    for (i, name) in names.iter().enumerate() {
        let rel = if *name == ".package-lock.json" { "node_modules/.package-lock.json".to_string() } else { format!("p{i}/{name}") };
        write(&d, &rel, &data("npm/basic-v3.json"));
    }
    write(&d, "node_modules/left-pad/package-lock.json", b"{\"x\":1}");
    let e = err("lockfile_diff", obj(vec![root_arg(&d)]));
    assert!(e.contains(&format!("{} lockfiles changed", names.len())), "{e}");
    assert!(!e.contains("left-pad"), "a vendored package's lockfile is not the project's: {e}");
}

/// The name a committed fixture has in a real project (`uv-new.lock` -> `uv.lock`).
fn real_name(fixture: &str) -> &'static str {
    let stem = fixture.rsplit('/').next().unwrap();
    match stem.split('-').next().unwrap() {
        "cargo" => "Cargo.lock",
        "uv" => "uv.lock",
        "poetry" => "poetry.lock",
        "pdm" => "pdm.lock",
        "pip" => "requirements.txt",
        "gomod" => "go.mod",
        "gosum" => "go.sum",
        other => panic!("no file name for {other}"),
    }
}

#[test]
fn cargo_python_and_go_through_git() {
    // honest upgrades: the old project committed, the new one in the working
    // tree, found by discovery under its real file name
    let pairs = [
        ("cargo/cargo-old-v3.lock", "cargo/cargo-new-v4.lock"),
        ("python/uv-old.lock", "python/uv-new.lock"),
        ("python/poetry-old.lock", "python/poetry-new.lock"),
        ("python/pdm-old.lock", "python/pdm-new.lock"),
        ("python/pip-old.txt", "python/pip-new.txt"),
        ("go/gomod-old.mod", "go/gomod-new.mod"),
        ("go/gosum-old.sum", "go/gosum-new.sum"),
    ];
    let mut changes = 0;
    for (b, a) in pairs {
        let name = real_name(b);
        let d = repo("lock-eco");
        write(&d, name, &data(b));
        commit(&d, "old");
        write(&d, name, &data(a));
        let v = ok("lockfile_diff", obj(vec![root_arg(&d), ("top", n(0))]));
        assert_eq!(str_of(&v, "path"), name);
        same_as_engine_named(b, &v, name, &data(b), &data(a));
        changes += num_of(&v, "changes_total");
        // the same pair as texts, with the format named
        let fmt = lockdiff::detect(name, b"").unwrap().name();
        let t = ok(
            "lockfile_diff",
            obj(vec![("before", s(text(b))), ("after", s(text(a))), ("format", s(fmt)), ("top", n(0))]),
        );
        assert_eq!(get(&t, "changes"), get(&v, "changes"), "{b}: texts and git disagree");
        assert_eq!(get(&t, "signals"), get(&v, "signals"), "{b}: texts and git disagree");
    }
    // go.mod and go.sum change together in a Go update: the tool asks which
    let d = repo("lock-go");
    write(&d, "go.mod", &data("go/gomod-old.mod"));
    write(&d, "go.sum", &data("go/gosum-old.sum"));
    commit(&d, "old");
    write(&d, "go.mod", &data("go/gomod-new.mod"));
    write(&d, "go.sum", &data("go/gosum-new.sum"));
    let e = err("lockfile_diff", obj(vec![root_arg(&d)]));
    assert!(e.contains("2 lockfiles changed") && e.contains("go.mod, go.sum"), "{e}");
    // a requirements file under another name is still found
    let d = repo("lock-req");
    write(&d, "requirements-dev.txt", &data("python/pip-old.txt"));
    commit(&d, "old");
    write(&d, "requirements-dev.txt", &data("python/pip-new.txt"));
    let v = ok("lockfile_diff", obj(vec![root_arg(&d)]));
    assert_eq!(str_of(&v, "path"), "requirements-dev.txt");

    // each tampered file, committed on top of its base, raises exactly its signals
    let mut n_cases = 0;
    for line in text("tampered/cases.tsv").lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        let (case, before, want) = (f[0], f[1], f[2]);
        let file = std::fs::read_dir(format!("{DATA}/tampered"))
            .unwrap()
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .find(|x| x.rsplit_once('.').map(|(stem, _)| stem) == Some(case))
            .unwrap();
        let name = real_name(&file);
        let d = repo("lock-tamper");
        write(&d, name, &data(before));
        let base = commit(&d, "base");
        write(&d, name, &data(&format!("tampered/{file}")));
        commit(&d, case);
        let v = ok("lockfile_diff", obj(vec![root_arg(&d), ("base_ref", s(&base)), ("top", n(0))]));
        assert_eq!(str_of(&v, "path"), name, "{case}");
        assert_eq!(signal_kinds(&v).join(","), want, "{case}");
        same_as_engine_named(case, &v, name, &data(before), &data(&format!("tampered/{file}")));
        n_cases += 1;
    }
    assert!(n_cases >= 21, "only {n_cases} tampered cases");
    println!(
        "oracle: lockfile_diff on Cargo.lock, uv.lock, poetry.lock, pdm.lock, requirements.txt, go.mod and go.sum (lockdiff's fixtures, read as cargo, uv, Poetry, PDM, pip and go read them): \
         7 honest upgrades ({changes} changes) found by name through git and equal as texts; {n_cases} tampered files raise exactly their signals, each report equal to the engine"
    );
}
