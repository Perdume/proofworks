//! The `lockdiff` command line (GAPS.md G5 conventions).

use std::io::Write;
use std::process::{Command, Output, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_lockdiff");
const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data");

fn run(args: &[&str], stdin: Option<&[u8]>) -> Output {
    let mut c = Command::new(BIN)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let mut i = c.stdin.take().unwrap();
        if let Some(b) = stdin {
            i.write_all(b).unwrap();
        }
    }
    c.wait_with_output().unwrap()
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}
fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}
fn data(p: &str) -> String {
    format!("{DATA}/{p}")
}

#[test]
fn help_and_version() {
    for a in ["--help", "-h", "help"] {
        let o = run(&[a], None);
        assert_eq!(o.status.code(), Some(0));
        assert!(out(&o).starts_with("lockdiff - "), "{a}");
        assert!(out(&o).contains("--fail-on"));
        assert!(err(&o).is_empty());
    }
    let o = run(&["--version"], None);
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(out(&o), format!("lockdiff {}\n", env!("CARGO_PKG_VERSION")));
}

#[test]
fn usage_errors_exit_2() {
    for args in [
        &[][..],
        &["--bogus"],
        &["one.json"],
        &["a", "b", "c"],
        &["--top"],
        &["--top", "x", "a", "b"],
        &["--fail-on", "urgent", "a", "b"],
        &["--format", "bun", "a", "b"],
        &["-", "-"],
        &["explain", "no-such-signal"],
        &["list"],
    ] {
        let o = run(args, Some(b""));
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        let e = err(&o);
        assert!(e.starts_with("lockdiff: "), "{args:?}: {e}");
        assert!(e.ends_with("Try 'lockdiff --help'.\n"), "{args:?}: {e}");
        assert_eq!(e.lines().count(), 2, "{args:?}: {e}");
        assert!(out(&o).is_empty(), "{args:?}");
    }
}

#[test]
fn input_errors_exit_2() {
    let o = run(&[&data("npm/basic-v3.json"), "/no/such/file.json"], None);
    assert_eq!(o.status.code(), Some(2));
    assert!(err(&o).starts_with("lockdiff: /no/such/file.json: "));
    assert!(
        !err(&o).contains("Try 'lockdiff --help'"),
        "an input error is not a usage error"
    );
    let o = run(&["--bogus-option", "a", "b"], None);
    assert_eq!(
        err(&o),
        "lockdiff: unknown option '--bogus-option'\nTry 'lockdiff --help'.\n"
    );
    let o = run(
        &[
            &data("npm/basic-v3.json"),
            "-",
            "--name",
            "package-lock.json",
        ],
        Some(b"{\"lockfileVersion\":3,"),
    );
    assert_eq!(o.status.code(), Some(2));
    assert!(err(&o).contains("(after)"), "{}", err(&o));
    let o = run(
        &[
            &data("npm/basic-v3.json"),
            "-",
            "--name",
            "package-lock.json",
        ],
        Some(b"{\"lockfileVersion\":5}"),
    );
    assert_eq!(o.status.code(), Some(2));
    assert!(
        err(&o).contains("unsupported lockfileVersion 5"),
        "{}",
        err(&o)
    );
    let o = run(
        &[
            &data("npm/basic-v3.json"),
            "-",
            "--name",
            "package-lock.json",
        ],
        Some(b"<<<<<<< ours\n=======\n>>>>>>> theirs\n"),
    );
    assert_eq!(o.status.code(), Some(2));
    assert!(err(&o).contains("merge conflict"), "{}", err(&o));
}

#[test]
fn diff_text_and_exit_codes() {
    let (b, a) = (data("npm/basic-old-v3.json"), data("npm/basic-v3.json"));
    let o = run(&[&b, &a], None);
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(
        out(&o),
        std::fs::read_to_string(data("golden/basic-upgrade.txt")).unwrap()
    );

    let bad = data("signals/integrity-changed.json");
    let o = run(&[&a, &bad], None);
    assert_eq!(o.status.code(), Some(1), "a high signal fails by default");
    assert!(out(&o).contains("integrity-changed"));
    assert_eq!(
        run(&["--fail-on", "never", &a, &bad], None).status.code(),
        Some(0)
    );

    let medium = data("signals/install-script.json");
    assert_eq!(run(&[&a, &medium], None).status.code(), Some(0));
    assert_eq!(
        run(&["--fail-on", "medium", &a, &medium], None)
            .status
            .code(),
        Some(1)
    );
    assert_eq!(
        run(&["--fail-on", "low", &a, &medium], None).status.code(),
        Some(1)
    );
    let low = data("signals/insecure-url.json");
    assert_eq!(
        run(&["--fail-on", "medium", &a, &low], None).status.code(),
        Some(0)
    );
    assert_eq!(
        run(&["--fail-on", "low", &a, &low], None).status.code(),
        Some(1)
    );
}

#[test]
fn json_is_one_line() {
    let (b, a) = (data("npm/basic-old-v3.json"), data("npm/basic-v3.json"));
    let o = Command::new(BIN)
        .args(["--json", "npm/basic-old-v3.json", "npm/basic-v3.json"])
        .current_dir(DATA)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0));
    let s = out(&o);
    assert_eq!(s.matches('\n').count(), 1);
    assert_eq!(
        s,
        std::fs::read_to_string(data("golden/basic-upgrade.json")).unwrap()
    );
    assert!(
        s.starts_with("{\"input\":[\"npm/basic-old-v3.json\",\"npm/basic-v3.json\"],\"ok\":true,"),
        "{s}"
    );
    let o = run(&["--json", "--top", "1", &b, &a], None);
    let s = out(&o);
    assert!(s.contains("\"changes_total\":6"), "{s}");
    assert_eq!(s.matches("\"kind\":\"upgraded\"").count(), 1);

    // a high signal: ok false, exit 1, the signal as a finding
    let bad = data("signals/integrity-changed.json");
    let o = run(&["--json", &a, &bad], None);
    assert_eq!(o.status.code(), Some(1));
    let s = out(&o);
    assert!(s.contains("\"ok\":false,"), "{s}");
    let finding = "\"findings\":[{\"rule\":\"lockdiff/integrity-changed\",\"severity\":\"high\",\"message\":\"ms@2.1.3 (node_modules/ms): sha512-";
    assert!(s.contains(finding), "{s}");
    let o = run(&["--json", "--fail-on", "never", &a, &bad], None);
    assert_eq!(o.status.code(), Some(0));
    assert!(out(&o).contains("\"ok\":true,"));

    let o = run(&["list", "--json", &a], None);
    assert_eq!(o.status.code(), Some(0));
    let s = out(&o);
    assert_eq!(s.matches('\n').count(), 1, "one JSON line per input");
    // The path as a JSON string: a Windows path's backslashes are escaped.
    let a_json = a.replace('\\', "\\\\");
    let head =
        format!("{{\"input\":\"{a_json}\",\"ok\":true,\"format\":\"npm\",\"schema\":3,\"packages\":[{{");
    assert!(s.starts_with(&head), "{s}");
    let o = run(
        &["list", "--json", &data("signals/duplicate-key.json")],
        None,
    );
    let s = out(&o);
    assert!(
        s.contains("\"findings\":[{\"rule\":\"lockdiff/duplicate-key\",\"severity\":\"high\","),
        "{s}"
    );
}

#[test]
fn help_anywhere() {
    let help = out(&run(&["--help"], None));
    for args in [
        &["list", "--help"][..],
        &["no-such-command", "--help"],
        &["a.json", "b.json", "-h"],
        &["explain", "--help"],
    ] {
        let o = run(args, None);
        assert_eq!(o.status.code(), Some(0), "{args:?}");
        assert_eq!(out(&o), help, "{args:?}");
    }
    let o = run(&["list", "-V"], None);
    assert_eq!(out(&o), format!("lockdiff {}\n", env!("CARGO_PKG_VERSION")));
    // after `--`, --help is a file name
    let o = run(&["--", "--help", "x"], None);
    assert_eq!(o.status.code(), Some(2));
    assert!(err(&o).starts_with("lockdiff: --help: "), "{}", err(&o));
}

#[test]
fn stdin_and_top() {
    let a = std::fs::read(data("npm/basic-v3.json")).unwrap();
    let o = run(
        &["--top", "0", &data("npm/basic-old-v3.json"), "-"],
        Some(&a),
    );
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    assert!(out(&o).contains("chalk 3.0.0 -> 4.1.2"));
    let o = run(
        &[
            "--top",
            "2",
            &data("npm/basic-old-v3.json"),
            &data("npm/basic-v3.json"),
        ],
        None,
    );
    assert!(
        out(&o).contains("... 4 more (--top 0 lists all)"),
        "{}",
        out(&o)
    );
}

#[test]
fn list_and_explain() {
    let o = run(&["list", &data("signals/duplicate-key.json")], None);
    assert_eq!(o.status.code(), Some(0));
    let s = out(&o);
    assert!(s.contains("ms 2.1.3 registry node_modules/ms\n"), "{s}");
    assert!(
        s.contains("hazard duplicate-key packages[\"node_modules/ms\"].resolved: "),
        "{s}"
    );

    let o = run(&["explain"], None);
    assert_eq!(o.status.code(), Some(0));
    let s = out(&o);
    for k in lockdiff::SignalKind::ALL {
        assert!(s.contains(k.name()), "{}", k.name());
    }
    let o = run(&["explain", "new-host"], None);
    assert_eq!(out(&o).lines().count(), 1);
    assert!(out(&o).starts_with("new-host"));
}

#[test]
fn git_mode() {
    let dir = std::env::temp_dir().join(format!("lockdiff-cli-git-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let git = |args: &[&str]| {
        Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.invalid",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(&dir)
            .output()
    };
    if git(&["init", "-q"]).is_err() {
        eprintln!("git not found: skipping");
        return;
    }
    let lock = dir.join("package-lock.json");
    std::fs::write(&lock, "{}").unwrap();
    std::fs::write(dir.join("README"), "x").unwrap();
    git(&["add", "README"]).unwrap();
    git(&["commit", "-q", "-m", "first"]).unwrap();
    std::fs::copy(data("npm/basic-old-v3.json"), &lock).unwrap();
    git(&["add", "package-lock.json"]).unwrap();
    git(&["commit", "-q", "-m", "lock"]).unwrap();
    std::fs::copy(data("npm/basic-v3.json"), &lock).unwrap();

    let in_dir = |args: &[&str]| {
        Command::new(BIN)
            .args(args)
            .current_dir(&dir)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    };
    let o = in_dir(&["--git", "HEAD", "package-lock.json"]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    assert!(out(&o).contains("chalk 3.0.0 -> 4.1.2"), "{}", out(&o));
    let o = in_dir(&["--git", "HEAD~1..HEAD", "package-lock.json"]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    assert!(
        out(&o).contains("note: the file is new: every package counts as added"),
        "{}",
        out(&o)
    );
    let o = in_dir(&["--git", "nope", "package-lock.json"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(err(&o).contains("is not a commit"), "{}", err(&o));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cargo_python_go_files() {
    // detected by file name: copy fixtures to their real names
    let dir = std::env::temp_dir().join(format!("lockdiff-cli-formats-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (sub, from, to) in [
        ("old", "cargo/cargo-old-v3.lock", "Cargo.lock"),
        ("new", "cargo/cargo-new-v4.lock", "Cargo.lock"),
        ("old", "python/uv-old.lock", "uv.lock"),
        ("new", "python/uv-new.lock", "uv.lock"),
        ("old", "go/gosum-old.sum", "go.sum"),
        ("new", "go/gosum-new.sum", "go.sum"),
        ("new", "python/pip-new.txt", "requirements-dev.txt"),
    ] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
        std::fs::copy(data(from), dir.join(sub).join(to)).unwrap();
    }
    let p = |sub: &str, f: &str| dir.join(sub).join(f).display().to_string();
    // Cargo: a new git dependency is a high new-host signal: exit 1
    let o = run(&[&p("old", "Cargo.lock"), &p("new", "Cargo.lock")], None);
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
    let s = out(&o);
    assert!(
        s.starts_with("Cargo.lock v3 -> Cargo.lock v4: 8 -> 9 packages"),
        "{s}"
    );
    assert!(
        s.contains("  high   new-host            smallvec@1.13.2\n"),
        "{s}"
    );
    assert!(
        s.contains("  minor      memchr 2.6.4 -> 2.7.4  (direct)\n"),
        "{s}"
    );
    // uv: one JSON line, the format named
    let o = run(
        &[
            "--json",
            "--fail-on",
            "never",
            &p("old", "uv.lock"),
            &p("new", "uv.lock"),
        ],
        None,
    );
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    let s = out(&o);
    assert_eq!(s.lines().count(), 1);
    assert!(
        s.contains("\"before\":{\"format\":\"uv\",\"schema\":1,"),
        "{s}"
    );
    assert!(s.contains("\"rule\":\"lockdiff/install-script\""), "{s}");
    // go.sum: nothing suspicious, exit 0
    let o = run(&[&p("old", "go.sum"), &p("new", "go.sum")], None);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    assert!(out(&o).contains("signals: none"), "{}", out(&o));
    // requirements-dev.txt is a requirements file; stdin needs --name or --format
    let o = run(&["list", &p("new", "requirements-dev.txt")], None);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    assert!(
        out(&o).contains("docopt 0.6.2 registry docopt@0.6.2\n"),
        "{}",
        out(&o)
    );
    let bytes = std::fs::read(p("new", "go.sum")).unwrap();
    let o = run(&["list", "--name", "go.sum", "-"], Some(&bytes));
    assert!(
        out(&o).contains("golang.org/x/text v0.0.0-20170915032832-14c0d48ead0c registry"),
        "{}",
        out(&o)
    );
    assert!(out(&o).contains("[metadata-only]"), "{}", out(&o));
    let o = run(&["list", "--format", "nope", "x"], None);
    assert_eq!(o.status.code(), Some(2));
    assert!(
        err(&o).contains("known: npm, yarn, pnpm, cargo, poetry, uv, pdm, pip, gomod, gosum"),
        "{}",
        err(&o)
    );
    // a file of the wrong format is an input error (exit 2) naming the file
    let o = run(
        &[
            "--format",
            "cargo",
            &p("old", "uv.lock"),
            &p("new", "uv.lock"),
        ],
        None,
    );
    assert_eq!(o.status.code(), Some(2));
    assert!(err(&o).starts_with("lockdiff: "), "{}", err(&o));
    let _ = std::fs::remove_dir_all(&dir);
}
