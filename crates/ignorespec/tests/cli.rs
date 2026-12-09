//! The CLI on real directories, without git: every case of spec/cases is
//! laid out on disk (a bare `.git` directory holding `info/exclude` and a
//! `config` with `core.excludesFile` and `core.ignoreCase`), and
//! `ignorespec check -v -n -z --stdin` must print git's recorded answer for
//! every path. `make verify-full` compares the same CLI with git itself.

use ignorespec::case::{Case, EXCLUDES_FILE, INFO_EXCLUDE};
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn p(root: &Path, rel: &[u8]) -> PathBuf {
    root.join(std::ffi::OsStr::from_bytes(rel))
}

fn lay_out(c: &Case, root: &Path) -> PathBuf {
    let _ = std::fs::remove_dir_all(root);
    let wt = root.join("w");
    std::fs::create_dir_all(wt.join(".git/info")).unwrap();
    std::fs::create_dir_all(root.join("home")).unwrap();
    let excl = root.join("excludes");
    let mut cfg = format!("[core]\n\tignorecase = {}\n", c.ignore_case);
    for (name, content) in &c.files {
        if name == INFO_EXCLUDE {
            std::fs::write(wt.join(".git/info/exclude"), content).unwrap();
        } else if name == EXCLUDES_FILE {
            std::fs::write(&excl, content).unwrap();
            cfg.push_str(&format!("\texcludesFile = {}\n", excl.display()));
        } else {
            let f = p(&wt, name.as_bytes());
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, content).unwrap();
        }
    }
    std::fs::write(wt.join(".git/config"), cfg).unwrap();
    for t in &c.tree {
        let f = p(&wt, t);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, b"").unwrap();
    }
    wt
}

#[test]
fn check_matches_recorded_git_answers() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("spec/cases");
    let root = std::env::temp_dir().join(format!("ignorespec-cli-test-{}", std::process::id()));
    let mut n = 0;
    let mut bad = Vec::new();
    for (file, take) in [
        ("hier.txt", 250),
        ("icase.txt", 120),
        ("bytes.txt", 120),
        ("legacy/prefix-git-2.43.txt", 60),
    ] {
        let text = std::fs::read_to_string(dir.join(file)).unwrap();
        for c in Case::parse_many(&text).unwrap().into_iter().take(take) {
            n += 1;
            let wt = lay_out(&c, &root);
            let excl = root.join("excludes");
            let universe = c.universe();
            let mut input = Vec::new();
            for (path, _) in &universe {
                input.extend_from_slice(path);
                input.push(0);
            }
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_ignorespec"));
            if c.before_2_52 {
                cmd.arg("--before-2.52");
            }
            let mut child = cmd
                .args(["check", "-v", "-n", "-z", "--stdin"])
                .current_dir(&wt)
                .env("HOME", root.join("home"))
                .env("XDG_CONFIG_HOME", root.join("home/.config"))
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env_remove("GIT_CONFIG_GLOBAL")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            child.stdin.take().unwrap().write_all(&input).unwrap();
            let out = child.wait_with_output().unwrap();
            let fields: Vec<&[u8]> = out.stdout.split(|&b| b == 0).collect();
            assert_eq!(
                fields.len(),
                4 * universe.len() + 1,
                "{}: output shape",
                c.id
            );
            let expect = c.expect.as_ref().unwrap();
            for (k, (path, is_dir)) in universe.iter().enumerate() {
                let f = &fields[4 * k..4 * k + 4];
                assert_eq!(f[3], &path[..]);
                let want = expect
                    .iter()
                    .find(|e| &e.path == path && e.is_dir == *is_dir);
                let got_src =
                    String::from_utf8_lossy(f[0]).replace(&*excl.to_string_lossy(), EXCLUDES_FILE);
                let ok = match want {
                    None => f[0].is_empty() && f[1].is_empty() && f[2].is_empty(),
                    Some(e) => {
                        got_src == e.source
                            && f[1] == e.line.to_string().as_bytes()
                            && f[2] == &e.pattern[..]
                    }
                };
                if !ok {
                    bad.push(format!(
                        "{}: {:?}: want {:?}, got {:?}",
                        c.id,
                        String::from_utf8_lossy(path),
                        want,
                        f
                    ));
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&root);
    assert!(bad.is_empty(), "{}", bad[..bad.len().min(20)].join("\n"));
    println!(
        "cli: {n} working trees on disk, check -v -n -z --stdin agrees with recorded git answers"
    );
}

/// `ignorespec glob` on real directories (the file-system `Tree`): glob cases
/// from spec/glob laid out on disk must expand to bash's recorded words.
#[test]
fn glob_matches_recorded_bash_answers() {
    use ignorespec::case::GlobCase;
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("spec/glob");
    let root = std::env::temp_dir().join(format!("ignorespec-glob-test-{}", std::process::id()));
    let (mut n, mut bad) = (0, Vec::new());
    for (file, take) in [
        ("basics.txt", 1000),
        ("random.txt", 400),
        ("portable.txt", 400),
    ] {
        let text = std::fs::read_to_string(dir.join(file)).unwrap();
        for c in GlobCase::parse_many(&text).unwrap().into_iter().take(take) {
            n += 1;
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            for t in &c.tree {
                let f = p(&root, t);
                if t.ends_with(b"/") {
                    std::fs::create_dir_all(&f).unwrap();
                } else {
                    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
                    std::fs::write(f, b"").unwrap();
                }
            }
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_ignorespec"));
            cmd.arg("-C").arg(&root).args(["glob", "-z"]);
            if c.opts.dotglob {
                cmd.arg("--dotglob");
            }
            if c.opts.nocaseglob {
                cmd.arg("--nocaseglob");
            }
            if !c.opts.globstar {
                cmd.arg("--no-globstar");
            }
            cmd.arg("--").arg(std::ffi::OsStr::from_bytes(&c.word));
            let out = cmd.output().unwrap();
            assert!(
                out.status.success(),
                "{}: {}",
                c.id,
                String::from_utf8_lossy(&out.stderr)
            );
            let mut got: Vec<&[u8]> = out.stdout.split(|&b| b == 0).collect();
            assert_eq!(got.pop(), Some(&b""[..]));
            let want: Vec<&[u8]> = c.expect.as_ref().unwrap().iter().map(|w| &w[..]).collect();
            if got != want {
                bad.push(format!(
                    "{}: {:?}: want {:?}, got {:?}",
                    c.id,
                    String::from_utf8_lossy(&c.word),
                    want,
                    got
                ));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&root);
    assert!(bad.is_empty(), "{}", bad[..bad.len().min(20)].join("\n"));
    println!("cli: {n} glob cases on disk, ignorespec glob -z gives bash's words");
}
