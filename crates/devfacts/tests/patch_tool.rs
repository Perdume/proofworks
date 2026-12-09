//! patch_apply and diff_unique: refusals, atomicity, root confinement,
//! file operations, and diff_unique round trips.

mod patch_support;

use mcpserve::json;
use patch_support::*;

const BLOCK: &str =
    "    x = load()\n    if x is None:\n        return 0\n    y = x + 1\n    return y\n\n";

fn three_copies() -> String {
    format!("def a():\n{BLOCK}def b():\n{BLOCK}def c():\n{BLOCK}")
}

/// A plain 3-line-context patch for the middle copy (its context also matches the others).
const PLAIN_B: &str = "--- a/m.py\n+++ b/m.py\n@@ -9,6 +9,6 @@\n     x = load()\n     if x is None:\n         return 0\n-    y = x + 1\n+    y = x + 2\n     return y\n \n";

fn apply(d: &Dir, patch: &str) -> mcpserve::ToolResult {
    call(
        "patch_apply",
        &args(&[("root", d.root()), ("patch", json::s(patch))]),
    )
}

#[test]
fn ambiguous_hunk_is_refused_with_every_candidate() {
    let d = Dir::new("amb");
    d.write("m.py", &three_copies());
    let before = d.snapshot();
    let r = apply(&d, PLAIN_B);
    let o = structured(&r);
    assert!(!bool_at(o, "ok") && !bool_at(o, "written"));
    assert_eq!(d.snapshot(), before);
    assert_eq!(str_at(o, "files.0.status"), "refused");
    assert_eq!(str_at(o, "files.0.hunks.0.status"), "ambiguous");
    assert_eq!(ints(o, "files.0.hunks.0.candidates"), [2, 9, 16]);
    assert_eq!(u_at(o, "files.0.hunks.0.git_would_pick"), 9);
    assert!(
        str_at(o, "files.0.hunks.0.hint").contains("git apply would have silently used line 9")
    );
    assert!(
        r.summary
            == "Refused, nothing was written: m.py hunk 1 matches 3 places (lines 2, 9, 16); git apply would silently use line 9.",
        "{}",
        r.summary
    );
    assert!(str_at(o, "next_steps.0").contains("diff_unique"));
}

#[test]
fn not_found_reports_the_differing_line() {
    let d = Dir::new("nf");
    // Someone already changed `x + 1` to `x+1` in b().
    d.write(
        "m.py",
        &three_copies().replacen(
            "def b():\n    x = load()\n    if x is None:\n        return 0\n    y = x + 1",
            "def b():\n    x = load()\n    if x is None:\n        return 0\n    y = x+1",
            1,
        ),
    );
    let patch = "--- a/m.py\n+++ b/m.py\n@@ -8,7 +8,7 @@\n def b():\n     x = load()\n     if x is None:\n-    y = x + 1\n+    y = x + 2\n";
    // Not a valid hunk (fewer body lines than the header counts) -> tool error.
    let r = apply(&d, patch);
    assert!(
        r.is_error && r.summary.contains("not a valid unified diff"),
        "{}",
        r.summary
    );
    let patch = "--- a/m.py\n+++ b/m.py\n@@ -8,6 +8,6 @@\n def b():\n     x = load()\n     if x is None:\n         return 0\n-    y = x + 1\n+    y = x + 2\n     return y\n";
    let r = apply(&d, patch);
    let o = structured(&r);
    assert_eq!(str_at(o, "files.0.hunks.0.status"), "not_found");
    assert_eq!(u_at(o, "files.0.hunks.0.closest.line"), 8);
    assert_eq!(u_at(o, "files.0.hunks.0.closest.of"), 6);
    assert_eq!(u_at(o, "files.0.hunks.0.closest.matching"), 5);
    assert_eq!(u_at(o, "files.0.hunks.0.closest.first_difference"), 5);
    assert_eq!(
        str_at(o, "files.0.hunks.0.closest.expected"),
        "    y = x + 1"
    );
    assert_eq!(str_at(o, "files.0.hunks.0.closest.found"), "    y = x+1");
    assert_eq!(
        r.summary,
        "Refused, nothing was written: m.py hunk 1 matches nowhere (closest: line 8, 5 of 6 lines match)."
    );
    // Lines that occur nowhere: no closest match.
    let r = apply(
        &d,
        "--- a/m.py\n+++ b/m.py\n@@ -1,2 +1,2 @@\n nothing\n-like this\n+at all\n",
    );
    let o = structured(&r);
    assert_eq!(str_at(o, "files.0.hunks.0.status"), "not_found");
    assert_eq!(*get(o, "files.0.hunks.0.closest"), json::null());
}

#[test]
fn other_hunks_of_a_refused_file_keep_their_lines() {
    let d = Dir::new("mixed");
    let mut text = three_copies();
    text.insert_str(0, "# header\n");
    d.write("m.py", &text);
    let patch = format!(
        "--- a/m.py\n+++ b/m.py\n@@ -1,2 +1,2 @@\n-# header\n+# HEADER\n def a():\n{}",
        "@@ -10,6 +10,6 @@\n     x = load()\n     if x is None:\n         return 0\n-    y = x + 1\n+    y = x + 2\n     return y\n \n"
    );
    let o = structured(&apply(&d, &patch)).clone();
    assert_eq!(str_at(&o, "files.0.hunks.0.status"), "ok");
    assert_eq!(u_at(&o, "files.0.hunks.0.line"), 1);
    assert_eq!(str_at(&o, "files.0.hunks.1.status"), "ambiguous");
    assert_eq!(d.read("m.py"), text);
}

#[test]
fn multi_file_patch_is_all_or_nothing() {
    let d = Dir::new("atomic");
    d.write("one.txt", "alpha\nbeta\ngamma\n");
    d.write("m.py", &three_copies());
    let first = "--- a/one.txt\n+++ b/one.txt\n@@ -1,3 +1,3 @@\n alpha\n-beta\n+BETA\n gamma\n";
    // Second file ambiguous.
    let before = d.snapshot();
    let o = structured(&apply(&d, &format!("{first}{PLAIN_B}"))).clone();
    assert_eq!(str_at(&o, "files.0.status"), "ok");
    assert_eq!(str_at(&o, "files.1.status"), "refused");
    assert!(!bool_at(&o, "written"));
    assert_eq!(
        d.snapshot(),
        before,
        "first file changed although the second was refused"
    );
    // Second file missing.
    let o = structured(&apply(
        &d,
        &format!("{first}--- a/missing.txt\n+++ b/missing.txt\n@@ -1 +1 @@\n-a\n+b\n"),
    ))
    .clone();
    assert_eq!(str_at(&o, "files.1.status"), "error");
    assert!(str_at(&o, "files.1.error").contains("no such file"));
    assert_eq!(d.snapshot(), before);
    // Second file escapes root.
    let o = structured(&apply(
        &d,
        &format!("{first}--- a/../x.txt\n+++ b/../x.txt\n@@ -1 +1 @@\n-a\n+b\n"),
    ))
    .clone();
    assert_eq!(str_at(&o, "files.1.status"), "error");
    assert_eq!(d.snapshot(), before);
    // Dry run of a good patch writes nothing, then the real call writes.
    let r = call(
        "patch_apply",
        &args(&[
            ("root", d.root()),
            ("patch", json::s(first)),
            ("dry_run", json::b(true)),
        ]),
    );
    assert!(bool_at(structured(&r), "ok") && !bool_at(structured(&r), "written"));
    assert_eq!(
        r.summary,
        "Dry run: 1 hunk would apply to 1 file (one.txt line 1), each at exactly one place; nothing was written."
    );
    assert_eq!(d.snapshot(), before);
    let r = apply(&d, first);
    assert!(bool_at(structured(&r), "written"));
    assert_eq!(d.read("one.txt"), "alpha\nBETA\ngamma\n");
}

#[test]
fn successive_file_patches_see_earlier_ones() {
    let d = Dir::new("series");
    d.write("f.txt", "1\n2\n3\n4\n5\n");
    let p1 = "--- a/f.txt\n+++ b/f.txt\n@@ -1,3 +1,3 @@\n 1\n-2\n+two\n 3\n";
    let p2 = "--- a/f.txt\n+++ b/f.txt\n@@ -1,4 +1,4 @@\n 1\n two\n-3\n+three\n 4\n";
    let r = apply(&d, &format!("{p1}{p2}"));
    assert!(
        bool_at(structured(&r), "written"),
        "{}",
        json::to_string(structured(&r))
    );
    assert_eq!(d.read("f.txt"), "1\ntwo\nthree\n4\n5\n");
}

#[cfg(unix)]
#[test]
fn root_confinement() {
    use std::os::unix::fs::symlink;
    let outside = Dir::new("outside");
    outside.write("secret.txt", "a\n");
    let d = Dir::new("confine");
    d.write("ok.txt", "a\n");
    symlink(outside.path().join("secret.txt"), d.path().join("link.txt")).unwrap();
    symlink(outside.path(), d.path().join("linkdir")).unwrap();
    let hunk = "@@ -1 +1 @@\n-a\n+pwned\n";
    let cases = [
        (
            "--- a/../outside/secret.txt\n+++ b/../outside/secret.txt\n",
            "'..'",
        ),
        (
            "--- a/x/../../secret.txt\n+++ b/x/../../secret.txt\n",
            "'..'",
        ),
        (
            &*format!(
                "--- {0}\n+++ {0}\n",
                outside.path().join("secret.txt").display()
            ),
            "absolute",
        ),
        ("--- a/link.txt\n+++ b/link.txt\n", "symbolic link"),
        (
            "--- a/linkdir/secret.txt\n+++ b/linkdir/secret.txt\n",
            "symbolic link",
        ),
        ("--- a/.git/config\n+++ b/.git/config\n", ".git"),
        (
            "--- a/sub/.GIT/hooks/pre-commit\n+++ b/sub/.GIT/hooks/pre-commit\n",
            ".git",
        ),
    ];
    let before = (d.snapshot(), outside.snapshot());
    for (head, why) in cases {
        let r = apply(&d, &format!("{head}{hunk}"));
        let o = structured(&r);
        assert_eq!(str_at(o, "files.0.status"), "error", "{head}");
        assert!(
            str_at(o, "files.0.error").contains(why),
            "{head}: {}",
            str_at(o, "files.0.error")
        );
        assert!(!bool_at(o, "written"));
    }
    // Creating a file through a linked directory, or as a git patch.
    for p in [
        "--- /dev/null\n+++ b/linkdir/new.txt\n@@ -0,0 +1 @@\n+x\n",
        "diff --git a/linkdir/new.txt b/linkdir/new.txt\nnew file mode 100644\n--- /dev/null\n+++ b/linkdir/new.txt\n@@ -0,0 +1 @@\n+x\n",
        "diff --git a/ok.txt b/../escaped.txt\nsimilarity index 100%\nrename from ok.txt\nrename to ../escaped.txt\n",
    ] {
        let o = structured(&apply(&d, p)).clone();
        assert_eq!(
            str_at(&o, "files.0.status"),
            "error",
            "{p}: {}",
            json::to_string(&o)
        );
    }
    assert_eq!((d.snapshot(), outside.snapshot()), before);
    // Bad roots are tool errors.
    let r = call(
        "patch_apply",
        &args(&[
            (
                "root",
                json::s(d.path().join("ok.txt").display().to_string()),
            ),
            ("patch", json::s(format!("--- a/x\n+++ b/x\n{hunk}"))),
        ]),
    );
    assert!(
        r.is_error && r.summary.contains("not a directory"),
        "{}",
        r.summary
    );
    let r = call(
        "patch_apply",
        &args(&[
            ("root", json::s("/nonexistent/devfacts")),
            ("patch", json::s(format!("--- a/x\n+++ b/x\n{hunk}"))),
        ]),
    );
    assert!(r.is_error);
    // A root that is itself a symbolic link is fine (it is resolved first).
    let via = Dir::new("via");
    symlink(d.path(), via.path().join("r")).unwrap();
    let r = call(
        "patch_apply",
        &args(&[
            ("root", json::s(via.path().join("r").display().to_string())),
            (
                "patch",
                json::s(format!("--- a/ok.txt\n+++ b/ok.txt\n{hunk}")),
            ),
        ]),
    );
    assert!(bool_at(structured(&r), "written"));
    assert_eq!(d.read("ok.txt"), "pwned\n");
}

#[test]
fn strip_defaults_and_overrides() {
    let d = Dir::new("strip");
    d.write("src/x.c", "int a;\nint b;\n");
    // diff -u of two paths: no a/ b/ prefixes, so strip 0.
    let plain = "--- src/x.c.orig\n+++ src/x.c\n@@ -1,2 +1,2 @@\n int a;\n-int b;\n+int c;\n";
    let o = structured(&call(
        "patch_apply",
        &args(&[
            ("root", d.root()),
            ("patch", json::s(plain)),
            ("dry_run", json::b(true)),
        ]),
    ))
    .clone();
    assert_eq!(u_at(&o, "strip"), 0);
    assert!(bool_at(&o, "ok"), "{}", json::to_string(&o));
    assert_eq!(str_at(&o, "files.0.path"), "src/x.c");
    // Too large a strip.
    let o = structured(&call(
        "patch_apply",
        &args(&[
            ("root", d.root()),
            ("patch", json::s(plain)),
            ("strip", json::n(5u64)),
        ]),
    ))
    .clone();
    assert!(str_at(&o, "files.0.error").contains("cannot strip 5"));
    // Wrong strip: the file is not found, and the error says to set strip.
    let o = structured(&call(
        "patch_apply",
        &args(&[
            ("root", d.root()),
            ("patch", json::s(plain)),
            ("strip", json::n(1u64)),
        ]),
    ))
    .clone();
    assert!(
        str_at(&o, "files.0.error").contains("no such file")
            && str_at(&o, "files.0.error").contains("strip")
    );
    // git's mnemonic prefixes are not guessed.
    let o = structured(&apply(
        &d,
        "--- i/src/x.c\n+++ w/src/x.c\n@@ -1,2 +1,2 @@\n int a;\n-int b;\n+int c;\n",
    ))
    .clone();
    assert_eq!(u_at(&o, "strip"), 0);
    assert_eq!(str_at(&o, "files.0.status"), "error");
}

#[test]
fn create_delete_and_their_errors() {
    let d = Dir::new("cd");
    d.write("keep.txt", "k\n");
    d.write("del.txt", "one\ntwo\n");
    // Creating an existing file is an error.
    let o = structured(&apply(
        &d,
        "--- /dev/null\n+++ b/keep.txt\n@@ -0,0 +1 @@\n+x\n",
    ))
    .clone();
    assert!(str_at(&o, "files.0.error").contains("already exists"));
    // A deletion hunk without trailing context must reach the end of the file (git's rule).
    let o = structured(&apply(
        &d,
        "--- a/del.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-one\n",
    ))
    .clone();
    assert_eq!(str_at(&o, "files.0.status"), "refused");
    assert_eq!(str_at(&o, "files.0.hunks.0.status"), "not_found");
    assert!(
        str_at(&o, "files.0.hunks.0.hint").contains("whole file"),
        "{}",
        str_at(&o, "files.0.hunks.0.hint")
    );
    // The same as a git deletion of a file that has grown since.
    let o = structured(&apply(&d, "diff --git a/del.txt b/del.txt\ndeleted file mode 100644\n--- a/del.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-one\n")).clone();
    assert_eq!(str_at(&o, "files.0.status"), "refused");
    assert_eq!(u_at(&o, "hunks_refused"), 1);
    assert!(d.exists("del.txt"));
    // A full deletion and a creation in a new directory.
    let r = apply(
        &d,
        "--- a/del.txt\n+++ /dev/null\n@@ -1,2 +0,0 @@\n-one\n-two\n--- /dev/null\n+++ b/new/dir/n.txt\n@@ -0,0 +1 @@\n+n\n",
    );
    let o = structured(&r);
    assert!(bool_at(o, "written"), "{}", json::to_string(o));
    assert_eq!(str_at(o, "files.0.action"), "delete");
    assert_eq!(str_at(o, "files.1.action"), "create");
    assert!(!d.exists("del.txt"));
    assert_eq!(d.read("new/dir/n.txt"), "n\n");
    // No temporary files are left behind.
    assert!(
        d.snapshot().iter().all(|(p, _)| !p.contains(".devfacts-")),
        "{:?}",
        d.snapshot()
    );
}

#[cfg(unix)]
#[test]
fn permissions_are_kept_and_modes_applied() {
    use std::os::unix::fs::PermissionsExt;
    let d = Dir::new("modes");
    d.write("run.sh", "#!/bin/sh\necho a\n");
    std::fs::set_permissions(
        d.path().join("run.sh"),
        std::fs::Permissions::from_mode(0o750),
    )
    .unwrap();
    let r = apply(
        &d,
        "--- a/run.sh\n+++ b/run.sh\n@@ -1,2 +1,2 @@\n #!/bin/sh\n-echo a\n+echo b\n",
    );
    assert!(bool_at(structured(&r), "written"));
    assert_eq!(
        std::fs::metadata(d.path().join("run.sh"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o750
    );
    let r = apply(
        &d,
        "diff --git a/run.sh b/run.sh\nold mode 100750\nnew mode 100644\n",
    );
    let o = structured(&r);
    assert!(bool_at(o, "written"), "{}", json::to_string(o));
    assert_eq!(str_at(o, "files.0.mode"), "100644");
    assert_eq!(
        std::fs::metadata(d.path().join("run.sh"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o644
    );
}

#[test]
fn crlf_and_missing_final_newline_are_bytes() {
    let d = Dir::new("crlf");
    d.write("w.txt", "a\r\nb\r\nc");
    let r = apply(
        &d,
        "--- a/w.txt\n+++ b/w.txt\n@@ -1,3 +1,3 @@\n a\r\n-b\r\n+B\r\n c\n\\ No newline at end of file\n",
    );
    assert!(
        bool_at(structured(&r), "written"),
        "{}",
        json::to_string(structured(&r))
    );
    assert_eq!(d.read("w.txt"), "a\r\nB\r\nc");
}

#[test]
fn malformed_input_is_a_tool_error() {
    let d = Dir::new("bad");
    for (p, want) in [
        ("please change line 3 to foo", "no file patch found"),
        (
            "--- a/x\n+++ b/x\n@@ -1,3 +1,3 @@\n a\n",
            "not a valid unified diff",
        ),
        (
            "diff --git a/x b/x\nGIT binary patch\nliteral 0\nHcmV?d00001\n\n",
            "",
        ),
    ] {
        let r = apply(&d, p);
        if want.is_empty() {
            // Binary: reported per file.
            let o = structured(&r);
            assert!(
                str_at(o, "files.0.error").contains("binary"),
                "{}",
                json::to_string(o)
            );
        } else {
            assert!(
                r.is_error && r.summary.contains(want),
                "{p:?}: {}",
                r.summary
            );
        }
    }
    // Schema violations come back as tool errors too (the model can fix them).
    let r = call(
        "patch_apply",
        &args(&[("patch", json::s("x")), ("dryrun", json::b(true))]),
    );
    assert!(r.is_error);
    let r = call(
        "patch_apply",
        &args(&[
            ("root", d.root()),
            ("patch", json::s("x".repeat(super_len()))),
        ]),
    );
    assert!(r.is_error, "{}", r.summary);
}

fn super_len() -> usize {
    devfacts::tools::patch::MAX_PATCH_BYTES + 1
}

#[test]
fn diff_unique_round_trips_and_widens_context() {
    let d = Dir::new("diffu");
    let old = three_copies();
    d.write("m.py", &old);
    let new = {
        let i = old.match_indices("x + 1").nth(1).unwrap().0;
        format!("{}x + 2{}", &old[..i], &old[i + 5..])
    };
    let r = call(
        "diff_unique",
        &args(&[
            ("root", d.root()),
            ("path", json::s("m.py")),
            ("new_content", json::s(new.clone())),
        ]),
    );
    let o = structured(&r).clone();
    assert!(bool_at(&o, "verified"));
    assert_eq!(u_at(&o, "hunks.0.matches"), 1);
    assert_eq!(
        u_at(&o, "widened"),
        1,
        "the middle copy needs the `def b():` line"
    );
    assert!(str_at(&o, "diff").contains(" def b():\n"));
    assert_eq!(str_at(&o, "old_label"), "a/m.py");
    assert!(r.summary.contains("1 needed more than 3 lines"));
    // The same diff through patch_apply.
    let r = apply(&d, str_at(&o, "diff"));
    assert!(bool_at(structured(&r), "written"));
    assert_eq!(d.read("m.py"), new);
    // Now identical.
    let o = structured(&call(
        "diff_unique",
        &args(&[
            ("root", d.root()),
            ("path", json::s("m.py")),
            ("new_content", json::s(new.clone())),
        ]),
    ))
    .clone();
    assert!(bool_at(&o, "identical") && str_at(&o, "diff").is_empty() && bool_at(&o, "verified"));
}

#[test]
fn diff_unique_creation_inputs_and_notes() {
    let d = Dir::new("diffc");
    // Missing file: a creation diff that patch_apply then creates.
    let o = structured(&call(
        "diff_unique",
        &args(&[
            ("root", d.root()),
            ("path", json::s("pkg/new.rs")),
            ("new_content", json::s("fn f() {}\n")),
        ]),
    ))
    .clone();
    assert!(
        str_at(&o, "diff")
            .starts_with("--- /dev/null\n+++ b/pkg/new.rs\n@@ -0,0 +1 @@\n+fn f() {}\n"),
        "{}",
        str_at(&o, "diff")
    );
    assert!(str_at(&o, "notes.0").contains("creation"));
    assert!(bool_at(
        structured(&apply(&d, str_at(&o, "diff"))),
        "written"
    ));
    assert_eq!(d.read("pkg/new.rs"), "fn f() {}\n");
    // Lost final newline is pointed out.
    let o = structured(&call(
        "diff_unique",
        &args(&[
            ("old_content", json::s("a\nb\n")),
            ("new_content", json::s("a\nc")),
        ]),
    ))
    .clone();
    assert!(str_at(&o, "notes.0").contains("no final newline"));
    assert!(str_at(&o, "diff").contains("\\ No newline at end of file"));
    assert_eq!(str_at(&o, "old_label"), "a/file");
    // Input errors.
    for (a, want) in [
        (args(&[("new_content", json::s("x"))]), "give path"),
        (
            args(&[
                ("path", json::s("a")),
                ("old_content", json::s("x")),
                ("new_content", json::s("x")),
            ]),
            "not both",
        ),
        (
            args(&[
                ("root", d.root()),
                ("path", json::s("../x")),
                ("new_content", json::s("x")),
            ]),
            "'..'",
        ),
        (
            args(&[
                ("root", d.root()),
                ("path", json::s(".git/config")),
                ("new_content", json::s("x")),
            ]),
            ".git",
        ),
        (
            args(&[
                ("old_content", json::s("x")),
                ("new_content", json::s("y")),
                ("context", json::n(0u64)),
            ]),
            "",
        ),
    ] {
        let r = call("diff_unique", &a);
        assert!(r.is_error && r.summary.contains(want), "{}", r.summary);
    }
    d.write_bytes("bin.dat", b"\xff\xfe\x00");
    let r = call(
        "diff_unique",
        &args(&[
            ("root", d.root()),
            ("path", json::s("bin.dat")),
            ("new_content", json::s("x")),
        ]),
    );
    assert!(r.is_error && r.summary.contains("not UTF-8"));
}

#[test]
fn tool_definitions() {
    let defs = server().tool_definitions();
    let tools = json::as_array(&defs).unwrap();
    let find = |name: &str| {
        tools
            .iter()
            .find(|t| str_at(t, "name") == name)
            .unwrap_or_else(|| panic!("{name} not listed"))
    };
    let pa = find("patch_apply");
    assert!(bool_at(pa, "annotations.destructiveHint"));
    assert!(!bool_at(pa, "annotations.readOnlyHint"));
    assert!(!bool_at(pa, "annotations.openWorldHint"));
    assert!(has(pa, "outputSchema"));
    let du = find("diff_unique");
    assert!(bool_at(du, "annotations.readOnlyHint") && bool_at(du, "annotations.idempotentHint"));
    assert!(!bool_at(du, "annotations.openWorldHint"));
    for t in [pa, du] {
        assert!(
            str_at(t, "description").len() > 200,
            "descriptions say when to call the tool"
        );
    }
}

/// 3,000 mutated patches (header numbers, names, body lines, bytes): never an
/// internal error, never a write outside root, and a refused or failed call
/// leaves root unchanged.
#[test]
fn mutated_patches_never_escape_or_half_apply() {
    let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut rnd = move |n: usize| -> usize {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let parent = Dir::new("fuzz");
    let root = parent.path().join("root");
    let sibling = parent.path().join("sibling");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&sibling).unwrap();
    std::fs::write(sibling.join("m.py"), "outside\n").unwrap();
    let names = [
        "m.py",
        "../sibling/m.py",
        "/etc/hostname",
        ".git/x",
        "sub/../m.py",
        "new.py",
        "dir/new.py",
        "",
        "a b.py",
        "\"q\\tq.py\"",
    ];
    let base_patch = format!(
        "{PLAIN_B}--- a/one.txt\n+++ b/one.txt\n@@ -1,3 +1,3 @@\n alpha\n-beta\n+BETA\n gamma\n"
    );
    let snap = |p: &std::path::Path| -> Vec<(String, Vec<u8>)> {
        let mut v = Vec::new();
        for e in walk(p) {
            v.push((
                e.display().to_string(),
                std::fs::read(&e).unwrap_or_default(),
            ));
        }
        v
    };
    fn walk(p: &std::path::Path) -> Vec<std::path::PathBuf> {
        let mut out = Vec::new();
        let mut es: Vec<_> = std::fs::read_dir(p)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        es.sort();
        for e in es {
            if e.is_dir() {
                out.push(e.clone());
                out.extend(walk(&e));
            } else {
                out.push(e);
            }
        }
        out
    }
    let outside = snap(&sibling);
    let (mut written, mut refused, mut errors) = (0, 0, 0);
    for _ in 0..3000 {
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("m.py"), three_copies()).unwrap();
        std::fs::write(root.join("one.txt"), "alpha\nbeta\ngamma\n").unwrap();
        let mut lines: Vec<String> = base_patch.lines().map(String::from).collect();
        for _ in 0..1 + rnd(3) {
            let i = rnd(lines.len());
            match rnd(6) {
                0 => {
                    let nm = names[rnd(names.len())];
                    lines[i] = if rnd(2) == 0 {
                        format!("--- a/{nm}")
                    } else {
                        format!("+++ b/{nm}")
                    };
                }
                1 => lines[i] = format!("@@ -{},{} +{},{} @@", rnd(20), rnd(8), rnd(20), rnd(8)),
                2 => {
                    lines.remove(i);
                }
                3 => lines.insert(
                    i,
                    [" ", "-", "+"][rnd(3)].to_string() + ["    return y", "", "x"][rnd(3)],
                ),
                4 => {
                    let mut b = lines[i].clone().into_bytes();
                    if !b.is_empty() {
                        let k = rnd(b.len());
                        b[k] = b"+- @\\/.a\t"[rnd(9)];
                    }
                    lines[i] = String::from_utf8_lossy(&b).into_owned();
                }
                _ => {
                    let j = rnd(lines.len());
                    lines.swap(i, j);
                }
            }
            if lines.is_empty() {
                lines.push(String::from("--- a/m.py"));
            }
        }
        let patch = lines.join("\n") + "\n";
        let before = snap(&root);
        let r = call(
            "patch_apply",
            &args(&[
                ("root", json::s(root.display().to_string())),
                ("patch", json::s(patch.clone())),
            ]),
        );
        assert!(
            !r.summary.starts_with("internal error"),
            "{patch:?}: {}",
            r.summary
        );
        assert_eq!(snap(&sibling), outside, "wrote outside root: {patch:?}");
        let wrote = !r.is_error && bool_at(r.structured.as_ref().unwrap(), "written");
        if wrote {
            written += 1;
        } else {
            assert_eq!(
                snap(&root),
                before,
                "changed root without writing: {patch:?}"
            );
            if r.is_error {
                errors += 1
            } else {
                refused += 1
            }
        }
        for e in walk(&root) {
            assert!(
                !e.display().to_string().contains(".devfacts-"),
                "temporary file left: {}",
                e.display()
            );
        }
    }
    println!(
        "contract: patch_apply fuzz: 3000 mutated patches: {written} applied, {refused} refused, {errors} rejected as malformed; no write outside root, no partial write"
    );
}
