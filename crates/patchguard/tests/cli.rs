//! End-to-end tests of the `patchguard` command-line tool.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_patchguard");

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let p = std::env::temp_dir().join(format!("pg-cli-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Dir(p)
    }
    fn write(&self, rel: &str, s: &str) -> PathBuf {
        let p = self.0.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, s).unwrap();
        p
    }
    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.0.join(rel)).unwrap()
    }
    fn exists(&self, rel: &str) -> bool {
        self.0.join(rel).exists()
    }
    fn run(&self, args: &[&str], stdin: Option<&str>) -> Output {
        use std::io::Write;
        let mut c = Command::new(BIN);
        c.args(args).current_dir(&self.0);
        c.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
        let mut ch = c.spawn().unwrap();
        ch.stdin.take().unwrap().write_all(stdin.unwrap_or("").as_bytes()).unwrap();
        ch.wait_with_output().unwrap()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const BLOCK: &str = "    x = load()\n    if x is None:\n        return 0\n    y = x + 1\n    return y\n\n";

fn three_copies() -> String {
    format!("def a():\n{BLOCK}def b():\n{BLOCK}def c():\n{BLOCK}")
}

fn s(o: &Output) -> (i32, String, String) {
    (o.status.code().unwrap(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
}

/// A plain 3-line-context patch for the middle copy (its context also matches the others).
fn plain_patch_for_b() -> String {
    "--- a/m.py\n+++ b/m.py\n@@ -9,6 +9,6 @@\n     x = load()\n     if x is None:\n         return 0\n-    y = x + 1\n+    y = x + 2\n     return y\n \n"
        .to_string()
}

#[test]
fn refuses_ambiguous_and_writes_nothing() {
    let d = Dir::new("amb");
    let orig = three_copies();
    d.write("m.py", &orig);
    let (code, _, err) = s(&d.run(&["apply"], Some(&plain_patch_for_b())));
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("context matches 3 places (lines 2, 9, 16)"), "{err}");
    assert!(err.contains("git apply would have used line 9"), "{err}");
    assert_eq!(d.read("m.py"), orig);
    // JSON report.
    let (code, out, _) = s(&d.run(&["apply", "--json"], Some(&plain_patch_for_b())));
    assert_eq!(code, 1);
    assert!(out.contains("\"status\":\"ambiguous\",\"candidates\":[2,9,16],\"git_would_pick\":9"), "{out}");
    assert!(out.contains("\"written\":false"), "{out}");
}

#[test]
fn unique_diff_applies_and_check_does_not_write() {
    let d = Dir::new("uniq");
    let orig = three_copies();
    let want = orig.replacen(
        "def b():\n    x = load()\n    if x is None:\n        return 0\n    y = x + 1",
        "def b():\n    x = load()\n    if x is None:\n        return 0\n    y = x + 2",
        1,
    );
    let old = d.write("old.py", &orig);
    let new = d.write("new.py", &want);
    let (code, patch, _) = s(&d.run(&["diff", "--label-old", "a/m.py", "--label-new", "b/m.py", old.to_str().unwrap(), new.to_str().unwrap()], None));
    assert_eq!(code, 1, "diff exits 1 when files differ");
    assert!(patch.contains(" def b():\n"), "context widened to the function header:\n{patch}");
    d.write("m.py", &orig);
    let (code, _, err) = s(&d.run(&["check"], Some(&patch)));
    assert_eq!(code, 0, "{err}");
    assert_eq!(d.read("m.py"), orig, "--check writes nothing");
    let (code, _, err) = s(&d.run(&["apply"], Some(&patch)));
    assert_eq!(code, 0, "{err}");
    assert_eq!(d.read("m.py"), want);
    // Identical inputs: exit 0, no output.
    let (code, out, _) = s(&d.run(&["diff", old.to_str().unwrap(), old.to_str().unwrap()], None));
    assert_eq!((code, out.as_str()), (0, ""));
}

#[test]
fn reanchor_turns_a_git_diff_into_a_safe_one() {
    let d = Dir::new("re");
    let orig = three_copies();
    d.write("m.py", &orig);
    let (code, safe, err) = s(&d.run(&["reanchor"], Some(&plain_patch_for_b())));
    assert_eq!(code, 0, "{err}");
    assert!(safe.contains(" def b():\n"), "{safe}");
    // Drift: lines inserted at the top shift every line number.
    let drifted = format!("# one\n# two\n# three\n{orig}");
    d.write("m.py", &drifted);
    let (code, _, err) = s(&d.run(&["apply"], Some(&safe)));
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        d.read("m.py"),
        drifted.replacen(
            "def b():\n    x = load()\n    if x is None:\n        return 0\n    y = x + 1",
            "def b():\n    x = load()\n    if x is None:\n        return 0\n    y = x + 2",
            1
        )
    );
    // Re-anchoring against a file that has already drifted is refused.
    d.write("m.py", &drifted);
    let (code, _, err) = s(&d.run(&["reanchor"], Some(&plain_patch_for_b())));
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("does not match at its stated line"), "{err}");
}

#[test]
fn multi_file_patches_are_atomic() {
    let d = Dir::new("atomic");
    d.write("ok.txt", "one\ntwo\nthree\n");
    let orig = three_copies();
    d.write("m.py", &orig);
    let patch = format!("--- a/ok.txt\n+++ b/ok.txt\n@@ -1,3 +1,3 @@\n one\n-two\n+TWO\n three\n{}", plain_patch_for_b());
    let (code, _, _) = s(&d.run(&["apply"], Some(&patch)));
    assert_eq!(code, 1);
    assert_eq!(d.read("ok.txt"), "one\ntwo\nthree\n", "nothing is written when any hunk is refused");
}

#[test]
fn git_create_delete_rename() {
    let d = Dir::new("git");
    d.write("gone.txt", "bye\n");
    d.write("old/name.txt", "keep\nme\n");
    let patch = "diff --git a/new.txt b/new.txt\nnew file mode 100644\nindex 0000000..1111111\n--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1,2 @@\n+hello\n+world\ndiff --git a/gone.txt b/gone.txt\ndeleted file mode 100644\n--- a/gone.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-bye\ndiff --git a/old/name.txt b/new/name.txt\nsimilarity index 60%\nrename from old/name.txt\nrename to new/name.txt\n--- a/old/name.txt\n+++ b/new/name.txt\n@@ -1,2 +1,2 @@\n keep\n-me\n+you\n";
    let (code, _, err) = s(&d.run(&["apply"], Some(patch)));
    assert_eq!(code, 0, "{err}");
    assert_eq!(d.read("new.txt"), "hello\nworld\n");
    assert!(!d.exists("gone.txt"));
    assert!(!d.exists("old/name.txt"));
    assert_eq!(d.read("new/name.txt"), "keep\nyou\n");
    // Creating a file that exists is refused.
    d.write("new.txt", "x\n");
    let (code, _, err) = s(&d.run(&["apply"], Some(&patch[..patch.find("diff --git a/gone").unwrap()])));
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("already exists"), "{err}");
}

#[test]
fn paths_outside_the_tree_are_refused() {
    let d = Dir::new("trav");
    for p in ["--- a/../evil\n+++ b/../evil\n", "--- /etc/passwd\n+++ /etc/passwd\n"] {
        let patch = format!("{p}@@ -1 +1 @@\n-a\n+b\n");
        let (code, _, err) = s(&d.run(&["apply", "-p0"], Some(&patch)));
        assert_eq!(code, 2, "{err}");
        assert!(err.contains("outside the tree") || err.contains("strip"), "{err}");
    }
    assert!(!Path::new("/tmp/evil").exists() || std::fs::read_to_string("/tmp/evil").map(|c| c != "b\n").unwrap_or(true));
}
