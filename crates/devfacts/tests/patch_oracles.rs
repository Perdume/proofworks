//! patch_apply and diff_unique against the real programs: the `patchguard`
//! CLI (`apply --check --json`, `diff`) and `git apply` (the container's git).
//!
//! * drift subset (every probe case, every 4th mixed and hostile case, all
//!   three patch kinds): the tool's per-file and per-hunk verdict equals
//!   `patchguard apply --check --json`; whenever the tool writes, live
//!   `git apply` on the same file writes the same bytes;
//! * diff_unique's text equals `patchguard diff --label-old a/f --label-new b/f`;
//! * a git-format patch made by `git diff -M` (modify, create, delete,
//!   rename with edit, copy, mode change, nested new directory) applied by the
//!   tool and by `git apply` gives identical trees, file modes included.
//!
//! `make verify` builds the patchguard CLI and sets PATCHGUARD_BIN, and the
//! container has git, so both oracles run there. Run alone without them, the
//! comparisons that need a missing program say so and skip.

#[rustfmt::skip] // formatted by patchguard (rustfmt.toml there)
#[path = "../../patchguard/tests/common/drift.rs"]
mod drift;
mod patch_support;

use mcpserve::json::{self, Json};
use patch_support::*;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

fn run(cmd: &mut Command, stdin: &[u8]) -> (i32, Vec<u8>, String) {
    let mut ch = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    ch.stdin.take().unwrap().write_all(stdin).unwrap();
    let o = ch.wait_with_output().unwrap();
    (
        o.status.code().unwrap_or(-1),
        o.stdout,
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

fn git_cmd(dir: &Path) -> Command {
    let mut c = Command::new("git");
    c.current_dir(dir)
        .env("GIT_CEILING_DIRECTORIES", dir.parent().unwrap())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.invalid")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.invalid");
    c
}

/// The CLI's file entries reduced to what both report: status and, per
/// refused hunk, index/status/candidates/git pick/closest numbers.
fn cli_view(v: &Json) -> String {
    let mut out = Vec::new();
    for f in json::as_array(get(v, "files")).unwrap() {
        out.push(format!("file {}", str_at(f, "status")));
        if let Some(hs) = json::get(f, "hunks").and_then(json::as_array) {
            for h in hs {
                out.push(hunk_view(h));
            }
        }
    }
    out.join("\n")
}

fn tool_view(v: &Json) -> String {
    let mut out = Vec::new();
    for f in json::as_array(get(v, "files")).unwrap() {
        out.push(format!("file {}", str_at(f, "status")));
        for h in json::as_array(get(f, "hunks")).unwrap() {
            if str_at(h, "status") != "ok" {
                out.push(hunk_view(h));
            }
        }
    }
    out.join("\n")
}

fn hunk_view(h: &Json) -> String {
    let st = str_at(h, "status");
    // The CLI calls the 1-based hunk number "hunk", the tool "index".
    let idx = json::get(h, "index")
        .or_else(|| json::get(h, "hunk"))
        .and_then(json::as_u64)
        .unwrap();
    let mut s = format!(
        "  hunk {idx} {} {st} line {}",
        str_at(h, "header"),
        u_at(h, "patch_line")
    );
    if st == "ambiguous" {
        s += &format!(
            " cands {:?} git {}",
            ints(h, "candidates"),
            u_at(h, "git_would_pick")
        );
    }
    if let Some(c) = json::get(h, "closest").filter(|c| **c != json::null()) {
        s += &format!(
            " closest {} {} {}",
            u_at(c, "line"),
            u_at(c, "matching"),
            u_at(c, "first_difference")
        );
    }
    s
}

#[test]
fn drift_subset_matches_patchguard_cli_and_git_apply() {
    let pg = patchguard_bin();
    let git = git();
    if pg.is_none() {
        println!(
            "patch oracles: patchguard CLI not built; CLI comparison skipped (make verify runs it)"
        );
    }
    if git.is_none() {
        println!("patch oracles: git not installed; git apply comparison skipped");
    }
    let d = Dir::new("oracle-tool");
    let g = Dir::new("oracle-git");
    let (mut n, mut cli_cmp, mut git_cmp, mut diff_cmp) = (0, 0, 0, 0);
    for c in drift::cases()
        .iter()
        .filter(|c| c.set == "probe" || c.id % 4 == 0)
    {
        for (kind, patch) in drift::patches(c) {
            n += 1;
            let tag = format!("{}-{} {kind}", c.set, c.id);
            d.write("f", &c.drifted);
            if let Some(pg) = &pg {
                let (code, out, err) = run(
                    Command::new(pg)
                        .args(["apply", "--check", "--json"])
                        .current_dir(d.path()),
                    &patch,
                );
                assert!(
                    code == 0 || code == 1,
                    "{tag}: patchguard exit {code}: {err}"
                );
                let cli = json::parse(std::str::from_utf8(&out).unwrap()).unwrap();
                let r = call(
                    "patch_apply",
                    &args(&[
                        ("root", d.root()),
                        ("patch", json::s(String::from_utf8(patch.clone()).unwrap())),
                        ("dry_run", json::b(true)),
                    ]),
                );
                let t = structured(&r);
                assert_eq!(bool_at(t, "ok"), bool_at(&cli, "ok"), "{tag}");
                assert_eq!(u_at(t, "hunks_refused"), u_at(&cli, "refused"), "{tag}");
                assert_eq!(u_at(t, "hunks_total"), u_at(&cli, "hunks"), "{tag}");
                assert_eq!(tool_view(t), cli_view(&cli), "{tag}");
                cli_cmp += 1;
            }
            let r = call(
                "patch_apply",
                &args(&[
                    ("root", d.root()),
                    ("patch", json::s(String::from_utf8(patch.clone()).unwrap())),
                ]),
            );
            let t = structured(&r);
            if bool_at(t, "written") && git.is_some() {
                g.write("f", &c.drifted);
                let (code, _, err) = run(git_cmd(g.path()).arg("apply"), &patch);
                assert_eq!(code, 0, "{tag}: tool applied but git apply failed: {err}");
                assert_eq!(
                    std::fs::read(g.path().join("f")).unwrap(),
                    std::fs::read(d.path().join("f")).unwrap(),
                    "{tag}: bytes differ from git apply"
                );
                git_cmp += 1;
            }
        }
        if let Some(pg) = &pg {
            // diff_unique == `patchguard diff` (same labels, -U3).
            d.write("old", &c.base);
            d.write("new", &c.new);
            let (code, out, err) = run(
                Command::new(pg)
                    .args([
                        "diff",
                        "-q",
                        "--label-old",
                        "a/f",
                        "--label-new",
                        "b/f",
                        "old",
                        "new",
                    ])
                    .current_dir(d.path()),
                b"",
            );
            assert!(code <= 1, "{err}");
            let r = call(
                "diff_unique",
                &args(&[
                    ("old_content", json::s(c.base.clone())),
                    ("new_content", json::s(c.new.clone())),
                    ("label", json::s("f")),
                ]),
            );
            let t = structured(&r);
            assert_eq!(
                str_at(t, "diff").as_bytes(),
                out.as_slice(),
                "{}-{}: diff_unique differs from patchguard diff",
                c.set,
                c.id
            );
            assert!(bool_at(t, "verified"));
            diff_cmp += 1;
        }
    }
    println!(
        "oracle: patch: {n} drift runs; {cli_cmp} verdicts = patchguard apply --check --json; {git_cmp} applied = git apply bytes; {diff_cmp} diff_unique = patchguard diff"
    );
}

/// Files and their modes under `dir` (mode bits only on unix).
fn tree(dir: &Path) -> Vec<(String, u32, Vec<u8>)> {
    fn walk(base: &Path, d: &Path, out: &mut Vec<(String, u32, Vec<u8>)>) {
        let mut es: Vec<_> = std::fs::read_dir(d)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        es.sort();
        for p in es {
            if p.file_name().unwrap() == ".git" {
                continue;
            }
            let m = std::fs::symlink_metadata(&p).unwrap();
            if m.is_dir() {
                walk(base, &p, out);
            } else {
                #[cfg(unix)]
                let mode = {
                    use std::os::unix::fs::PermissionsExt;
                    m.permissions().mode() & 0o111
                };
                #[cfg(not(unix))]
                let mode = 0;
                out.push((
                    p.strip_prefix(base).unwrap().display().to_string(),
                    mode,
                    std::fs::read(&p).unwrap(),
                ));
            }
        }
    }
    let mut v = Vec::new();
    walk(dir, dir, &mut v);
    v
}

#[test]
fn git_format_patch_matches_git_apply() {
    if git().is_none() {
        println!("patch oracles: git not installed; git-format comparison skipped");
        return;
    }
    let block =
        "    x = load()\n    if x is None:\n        return 0\n    y = x + 1\n    return y\n\n";
    let long: String = (1..=40)
        .map(|i| format!("line {i} of a long file that git will see as renamed\n"))
        .collect();
    let files = [
        (
            "src/m.py",
            format!("def a():\n{block}def b():\n{block}def c():\n{block}"),
        ),
        ("old_name.txt", long.clone()),
        ("gone.txt", String::from("bye\n")),
        ("tool.sh", String::from("#!/bin/sh\necho hi\n")),
        (
            "base.cfg",
            (1..=30).map(|i| format!("key{i} = value {i}\n")).collect(),
        ),
        (
            "bin/run",
            (1..=20).map(|i| format!("echo step {i}\n")).collect(),
        ),
    ];
    let repo = Dir::new("git-repo");
    for (p, c) in &files {
        repo.write(p, c);
    }
    let git_ok = |args: &[&str]| {
        let (code, _, err) = run(git_cmd(repo.path()).args(args), b"");
        assert_eq!(code, 0, "git {args:?}: {err}");
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            repo.path().join("bin/run"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }
    git_ok(&["init", "-q"]);
    git_ok(&["add", "-A"]);
    git_ok(&["commit", "-qm", "base"]);
    let base_tree = tree(repo.path());
    // The change: edit the middle copy, rename with an edit, delete, create in a
    // new nested directory, chmod +x, copy with an edit.
    let m = &files[0].1;
    let m = {
        let i = m.match_indices("y = x + 1").nth(1).unwrap().0;
        format!("{}y = x + 2{}", &m[..i], &m[i + "y = x + 1".len()..])
    };
    repo.write("src/m.py", &m);
    std::fs::remove_file(repo.path().join("old_name.txt")).unwrap();
    repo.write(
        "docs/new_name.txt",
        &long.replace("line 20 of", "line twenty of"),
    );
    std::fs::remove_file(repo.path().join("gone.txt")).unwrap();
    repo.write("pkg/sub/created.rs", "fn main() {}\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            repo.path().join("tool.sh"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }
    repo.write(
        "copy.cfg",
        &files[4].1.replace("key7 = value 7", "key7 = seven"),
    );
    // An executable renamed with an edit and no mode lines keeps its mode.
    std::fs::rename(repo.path().join("bin/run"), repo.path().join("bin/start")).unwrap();
    repo.write("bin/start", &files[5].1.replace("step 3\n", "step three\n"));
    git_ok(&["add", "-A"]);
    let (code, patch, err) = run(
        git_cmd(repo.path()).args([
            "diff",
            "--cached",
            "-M",
            "-C",
            "--find-copies-harder",
            "HEAD",
        ]),
        b"",
    );
    assert_eq!(code, 0, "{err}");
    let patch = String::from_utf8(patch).unwrap();
    for needle in [
        "rename from old_name.txt",
        "rename to docs/new_name.txt",
        "rename from bin/run",
        "deleted file mode",
        "new file mode",
        "old mode 100644",
        "new mode 100755",
        "copy from base.cfg",
    ] {
        assert!(
            patch.contains(needle),
            "git diff did not produce {needle:?}:\n{patch}"
        );
    }
    let target = tree(repo.path());

    let restore = |dir: &Dir| {
        for (p, mode, c) in &base_tree {
            dir.write_bytes(p, c);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(
                    dir.path().join(p),
                    std::fs::Permissions::from_mode(0o644 | *mode),
                )
                .unwrap();
            }
            #[cfg(not(unix))]
            let _ = mode;
        }
    };
    let t = Dir::new("git-tool");
    restore(&t);
    let g = Dir::new("git-apply");
    restore(&g);

    let before = t.snapshot();
    let r = call(
        "patch_apply",
        &args(&[
            ("root", t.root()),
            ("patch", json::s(patch.clone())),
            ("dry_run", json::b(true)),
        ]),
    );
    assert!(
        bool_at(structured(&r), "ok"),
        "{}",
        json::to_string(structured(&r))
    );
    assert_eq!(t.snapshot(), before, "dry run wrote");
    let r = call(
        "patch_apply",
        &args(&[("root", t.root()), ("patch", json::s(patch.clone()))]),
    );
    let out = structured(&r);
    assert!(bool_at(out, "written"), "{}", json::to_string(out));
    let actions: Vec<(String, String)> = json::as_array(get(out, "files"))
        .unwrap()
        .iter()
        .map(|f| {
            (
                str_at(f, "path").to_string(),
                str_at(f, "action").to_string(),
            )
        })
        .collect();
    for want in [
        ("bin/start", "rename"),
        ("docs/new_name.txt", "rename"),
        ("gone.txt", "delete"),
        ("pkg/sub/created.rs", "create"),
        ("src/m.py", "modify"),
        ("copy.cfg", "copy"),
    ] {
        assert!(
            actions.iter().any(|(p, a)| p == want.0 && a == want.1),
            "{want:?} not in {actions:?}"
        );
    }
    let (code, _, err) = run(git_cmd(g.path()).arg("apply"), patch.as_bytes());
    assert_eq!(code, 0, "git apply: {err}");
    assert_eq!(
        tree(t.path()),
        tree(g.path()),
        "tool and git apply trees differ"
    );
    assert_eq!(
        tree(t.path()),
        target,
        "tool tree differs from the committed change"
    );
    println!(
        "oracle: patch: git diff -M -C patch with {} files: tool tree = git apply tree = intended tree (modes included)",
        actions.len()
    );
}
