//! `gitconfig doctor`: which files git reads, and what it reports in them.
//!
//! Each scenario is a directory tree (system file, `$HOME`, XDG directory,
//! repositories, linked worktrees, includes) built without git. The files
//! `doctor --files` names must be the expected ones, in git's order.
//! With `GITCONFIG_ORACLE_GIT=/path/to/git` (`make verify-full`), git runs
//! too, and the files its `config --list --show-origin` names must be the
//! same list (every file in a scenario holds at least one entry, so git
//! names each file it reads).

use std::path::{Path, PathBuf};
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_gitconfig");

struct Scenario {
    name: &'static str,
    /// (path relative to the scenario root, contents).
    files: &'static [(&'static str, &'static str)],
    /// Directories to create (for `objects/`, `refs/`, run directories).
    dirs: &'static [&'static str],
    /// Environment; `{root}` in a value is the scenario root.
    env: &'static [(&'static str, &'static str)],
    /// Where to run, relative to the root.
    cwd: &'static str,
    /// Where git's relative `--show-origin` paths start (after setup).
    top: &'static str,
    /// `doctor --files`, relative to the root.
    expect: &'static [&'static str],
}

fn repo(dir: &str) -> [String; 3] {
    [
        format!("{dir}/objects"),
        format!("{dir}/refs/heads"),
        format!("{dir}/refs/tags"),
    ]
}

const SCENARIOS: &[Scenario] = &[
    Scenario {
        name: "system, XDG, global and repository, run from a subdirectory",
        files: &[
            ("sys/gitconfig", "[sys]\n\tx = 1\n"),
            ("xdg/git/config", "[xdg]\n\tx = 1\n"),
            ("home/.gitconfig", "[home]\n\tx = 1\n"),
            ("home/.config/git/config", "[unused]\n\tx = 1\n"),
            ("repo/.git/HEAD", "ref: refs/heads/main\n"),
            ("repo/.git/config", "[core]\n\tbare = false\n"),
        ],
        dirs: &["repo/sub/dir"],
        env: &[
            ("GIT_CONFIG_SYSTEM", "{root}/sys/gitconfig"),
            ("XDG_CONFIG_HOME", "{root}/xdg"),
        ],
        cwd: "repo/sub/dir",
        top: "repo",
        expect: &[
            "sys/gitconfig",
            "xdg/git/config",
            "home/.gitconfig",
            "repo/.git/config",
        ],
    },
    Scenario {
        name: "default XDG directory, nested includes, outside a repository",
        files: &[
            ("home/.config/git/config", "[xdg]\n\tx = 1\n"),
            (
                "home/.gitconfig",
                "[a]\n\tx = 1\n[include]\n\tpath = inc/a.cfg\n[z]\n\tx = 1\n",
            ),
            (
                "home/inc/a.cfg",
                "[b]\n\tx = 1\n[include]\n\tpath = ~/b.cfg\n",
            ),
            ("home/b.cfg", "[c]\n\tx = 1\n"),
        ],
        dirs: &["out"],
        env: &[("GIT_CONFIG_NOSYSTEM", "1"), ("XDG_CONFIG_HOME", "")],
        cwd: "out",
        top: "out",
        expect: &[
            "home/.config/git/config",
            "home/.gitconfig",
            "home/inc/a.cfg",
            "home/b.cfg",
        ],
    },
    Scenario {
        name: "GIT_CONFIG_GLOBAL replaces both global files; includeIf gitdir and onbranch",
        files: &[
            ("sys/gitconfig", "[sys]\n\tx = 1\n"),
            ("g.cfg", "[g]\n\tx = 1\n"),
            ("home/.gitconfig", "[unused]\n\tx = 1\n"),
            ("xdg/git/config", "[unused]\n\tx = 1\n"),
            ("repo/.git/HEAD", "ref: refs/heads/main\n"),
            (
                "repo/.git/config",
                "[r]\n\tx = 1\n\
                 [includeIf \"gitdir:**/repo/\"]\n\tpath = extra.cfg\n\
                 [includeIf \"onbranch:main\"]\n\tpath = br.cfg\n\
                 [includeIf \"onbranch:other\"]\n\tpath = no.cfg\n\
                 [includeIf \"gitdir:/nowhere/\"]\n\tpath = no.cfg\n",
            ),
            ("repo/.git/extra.cfg", "[extra]\n\tx = 1\n"),
            ("repo/.git/br.cfg", "[br]\n\tx = 1\n"),
            ("repo/.git/no.cfg", "[no]\n\tx = 1\n"),
        ],
        dirs: &[],
        env: &[
            ("GIT_CONFIG_SYSTEM", "{root}/sys/gitconfig"),
            ("GIT_CONFIG_GLOBAL", "{root}/g.cfg"),
            ("XDG_CONFIG_HOME", "{root}/xdg"),
        ],
        cwd: "repo",
        top: "repo",
        expect: &[
            "sys/gitconfig",
            "g.cfg",
            "repo/.git/config",
            "repo/.git/extra.cfg",
            "repo/.git/br.cfg",
        ],
    },
    Scenario {
        name: "GIT_CONFIG_NOSYSTEM=true wins over GIT_CONFIG_SYSTEM; missing files skipped",
        files: &[
            ("sys/gitconfig", "[sys]\n\tx = 1\n"),
            ("repo/.git/HEAD", "ref: refs/heads/main\n"),
            (
                "repo/.git/config",
                "[r]\n\tx = 1\n[include]\n\tpath = missing.cfg\n",
            ),
        ],
        dirs: &[],
        env: &[
            ("GIT_CONFIG_SYSTEM", "{root}/sys/gitconfig"),
            ("GIT_CONFIG_NOSYSTEM", "true"),
            ("GIT_CONFIG_GLOBAL", "{root}/none"),
        ],
        cwd: "repo",
        top: "repo",
        expect: &["repo/.git/config"],
    },
    Scenario {
        name: "linked worktree with extensions.worktreeConfig",
        files: &[
            ("main/.git/HEAD", "ref: refs/heads/main\n"),
            (
                "main/.git/config",
                "[core]\n\trepositoryformatversion = 1\n[extensions]\n\tworktreeConfig = true\n",
            ),
            ("main/.git/config.worktree", "[mainwt]\n\tx = 1\n"),
            ("main/.git/worktrees/wt/HEAD", "ref: refs/heads/wt\n"),
            ("main/.git/worktrees/wt/commondir", "../..\n"),
            ("main/.git/worktrees/wt/gitdir", "{root}/wt/.git\n"),
            ("main/.git/worktrees/wt/config.worktree", "[wt]\n\tx = 1\n"),
            ("wt/.git", "gitdir: ../main/.git/worktrees/wt\n"),
        ],
        dirs: &[],
        env: &[
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("GIT_CONFIG_GLOBAL", "{root}/none"),
        ],
        cwd: "wt",
        top: "wt",
        expect: &["main/.git/config", "main/.git/worktrees/wt/config.worktree"],
    },
    Scenario {
        name: "config.worktree without the extension is not read",
        files: &[
            ("main/.git/HEAD", "ref: refs/heads/main\n"),
            ("main/.git/config", "[core]\n\tbare = false\n"),
            ("main/.git/config.worktree", "[mainwt]\n\tx = 1\n"),
            ("main/.git/worktrees/wt/HEAD", "ref: refs/heads/wt\n"),
            ("main/.git/worktrees/wt/commondir", "../..\n"),
            ("main/.git/worktrees/wt/gitdir", "{root}/wt/.git\n"),
            ("main/.git/worktrees/wt/config.worktree", "[wt]\n\tx = 1\n"),
            ("wt/.git", "gitdir: ../main/.git/worktrees/wt\n"),
        ],
        dirs: &[],
        env: &[
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("GIT_CONFIG_GLOBAL", "{root}/none"),
        ],
        cwd: "wt",
        top: "wt",
        expect: &["main/.git/config"],
    },
    Scenario {
        name: "main worktree with extensions.worktreeConfig",
        files: &[
            ("main/.git/HEAD", "ref: refs/heads/main\n"),
            (
                "main/.git/config",
                "[core]\n\trepositoryformatversion = 1\n[extensions]\n\tworktreeConfig = true\n",
            ),
            ("main/.git/config.worktree", "[mainwt]\n\tx = 1\n"),
        ],
        dirs: &[],
        env: &[
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("GIT_CONFIG_GLOBAL", "{root}/none"),
        ],
        cwd: "main",
        top: "main",
        expect: &["main/.git/config", "main/.git/config.worktree"],
    },
    Scenario {
        name: "inside a bare repository, includes relative to it",
        files: &[
            ("bare.git/HEAD", "ref: refs/heads/main\n"),
            (
                "bare.git/config",
                "[core]\n\tbare = true\n[include]\n\tpath = more.cfg\n",
            ),
            ("bare.git/more.cfg", "[more]\n\tx = 1\n"),
        ],
        dirs: &[],
        env: &[
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("GIT_CONFIG_GLOBAL", "{root}/none"),
        ],
        cwd: "bare.git",
        top: "bare.git",
        expect: &["bare.git/config", "bare.git/more.cfg"],
    },
    Scenario {
        name: "GIT_DIR names the repository",
        files: &[
            ("store/HEAD", "ref: refs/heads/main\n"),
            ("store/config", "[core]\n\tbare = true\n"),
            ("home/.gitconfig", "[home]\n\tx = 1\n"),
        ],
        dirs: &["elsewhere"],
        env: &[("GIT_CONFIG_NOSYSTEM", "1"), ("GIT_DIR", "{root}/store")],
        cwd: "elsewhere",
        top: "elsewhere",
        expect: &["home/.gitconfig", "store/config"],
    },
];

fn root_for(name: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!("gitconfig-doctor-{}", std::process::id()));
    let slug: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let dir = base.join(slug);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::canonicalize(dir).unwrap()
}

fn subst(v: &str, root: &Path) -> String {
    v.replace("{root}", &root.to_string_lossy())
}

fn build(s: &Scenario) -> PathBuf {
    let root = root_for(s.name);
    for &(rel, text) in s.files {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, subst(text, &root)).unwrap();
        if rel.ends_with("/HEAD") && !rel.contains("/worktrees/") {
            for d in repo(p.parent().unwrap().to_str().unwrap()) {
                std::fs::create_dir_all(d).unwrap();
            }
        }
    }
    for d in s.dirs {
        std::fs::create_dir_all(root.join(d)).unwrap();
    }
    root
}

fn command(prog: &str, s: &Scenario, root: &Path) -> Command {
    let mut c = Command::new(prog);
    c.current_dir(root.join(s.cwd))
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", root.join("home"))
        .env("PWD", root.join(s.cwd))
        .env("GIT_CEILING_DIRECTORIES", root);
    for &(k, v) in s.env {
        c.env(k, subst(v, root));
    }
    c
}

fn relative(root: &Path, base: &Path, p: &[u8]) -> String {
    let p = Path::new(std::str::from_utf8(p).unwrap());
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        base.join(p)
    };
    let abs = std::fs::canonicalize(&abs).unwrap_or(abs);
    abs.strip_prefix(root)
        .unwrap_or(&abs)
        .to_string_lossy()
        .into_owned()
}

/// The distinct files git's `config --list --show-origin -z` names, in
/// order.
fn git_files(git: &str, s: &Scenario, root: &Path) -> Vec<String> {
    let out = command(git, s, root)
        .args(["config", "--list", "--show-origin", "-z"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}: git failed: {}",
        s.name,
        String::from_utf8_lossy(&out.stderr)
    );
    let mut files = Vec::new();
    let mut fields = out.stdout.split(|&b| b == 0);
    while let Some(origin) = fields.next() {
        let Some(path) = origin.strip_prefix(b"file:") else {
            break;
        };
        let _entry = fields.next();
        let f = relative(root, &root.join(s.top), path);
        if !files.contains(&f) {
            files.push(f);
        }
    }
    files
}

#[test]
fn files_git_reads() {
    let oracle = std::env::var("GITCONFIG_ORACLE_GIT").ok();
    let mut checked = 0;
    for s in SCENARIOS {
        let root = build(s);
        let out = command(BIN, s, &root)
            .args(["doctor", "--files"])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}: {}",
            s.name,
            String::from_utf8_lossy(&out.stderr)
        );
        let got: Vec<String> = out
            .stdout
            .split(|&b| b == b'\n')
            .filter(|l| !l.is_empty())
            .map(|l| relative(&root, &root.join(s.cwd), l))
            .collect();
        assert_eq!(got, s.expect, "{}", s.name);
        if let Some(git) = &oracle {
            assert_eq!(git_files(git, s, &root), s.expect, "{}: git", s.name);
            checked += 1;
        }
        let _ = std::fs::remove_dir_all(&root);
    }
    println!(
        "doctor files: {} scenarios name the files git reads{}",
        SCENARIOS.len(),
        if checked > 0 {
            format!(", and git names the same in all {checked}")
        } else {
            String::new()
        }
    );
}

fn doctor(s: &Scenario, args: &[&str]) -> (String, String, i32) {
    let root = build(s);
    let out = command(BIN, s, &root)
        .arg("doctor")
        .args(args)
        .output()
        .unwrap();
    let text = String::from_utf8(out.stdout)
        .unwrap()
        .replace(&*root.to_string_lossy(), "{root}");
    let err = String::from_utf8(out.stderr).unwrap();
    let _ = std::fs::remove_dir_all(&root);
    (text, err, out.status.code().unwrap())
}

#[test]
fn findings_across_files() {
    let s = Scenario {
        name: "findings across files",
        files: &[
            (
                "home/.gitconfig",
                "[user]\n\tname = x\n\tmail = x@y\n[include]\n\tpath = ~/.gitconfig.local\n",
            ),
            ("repo/.git/HEAD", "ref: refs/heads/main\n"),
            (
                "repo/.git/config",
                "[core]\n\tbare = maybe\n[color \"diff\"]\n\tmeta = bold #ff8800\n\
                 [include]\n\tpath = extra.cfg\n",
            ),
            (
                "repo/.git/extra.cfg",
                "[merge]\n\tverbosity = 6\n[remote \"o\"]\n\turl = https://u:pw@h/x\n",
            ),
        ],
        dirs: &[],
        env: &[("GIT_CONFIG_NOSYSTEM", "1")],
        cwd: "repo",
        top: "repo",
        expect: &[],
    };
    let (out, err, code) = doctor(&s, &[]);
    assert_eq!(
        out,
        "{root}/home/.gitconfig:3: UnknownKey: git does not know this key and ignores it: \
         did you mean user.email?\n\
         {root}/repo/.git/config:2: BadValue: git cannot parse this value: commands that read the key die\n\
         {root}/repo/.git/config:4: CommentedHexColor: unquoted #rrggbb starts a comment: the color is dropped\n\
         {root}/repo/.git/extra.cfg:2: MergeAbort: git merge, rebase and cherry-pick abort on it and leave .git/index.lock behind\n\
         {root}/repo/.git/extra.cfg:4: PlaintextPassword: password in a URL, in plain text\n"
    );
    assert_eq!(
        err,
        "doctor: 3 files read, 5 findings, 2 more notes (--all)\n"
    );
    assert_eq!(code, 1);
    let (all, err, code) = doctor(&s, &["--all"]);
    assert!(
        all.contains("{root}/repo/.git/config:4: InlineComment: "),
        "{all}"
    );
    assert!(
        all.contains(
            "{root}/home/.gitconfig:5: MissingInclude: git skips \
             {root}/home/.gitconfig.local without a word: it does not exist\n"
        ),
        "{all}"
    );
    assert_eq!(err, "doctor: 3 files read, 7 findings\n");
    assert_eq!(code, 1);

    // A clean setup: nothing printed, exit 0.
    let clean = Scenario {
        name: "clean",
        files: &[
            ("home/.gitconfig", "[user]\n\tname = x\n"),
            ("repo/.git/HEAD", "ref: refs/heads/main\n"),
            ("repo/.git/config", "[core]\n\tbare = false\n"),
        ],
        ..s
    };
    assert_eq!(
        doctor(&clean, &[]),
        (
            String::new(),
            "doctor: 2 files read, 0 findings\n".into(),
            0
        )
    );
}

#[test]
fn files_git_dies_on() {
    let base = Scenario {
        name: "unparsable",
        files: &[
            ("home/.gitconfig", "[user]\n\tname = x\n[bad\n"),
            ("repo/.git/HEAD", "ref: refs/heads/main\n"),
            ("repo/.git/config", "[core]\n\tbare = false\n"),
        ],
        dirs: &[],
        env: &[("GIT_CONFIG_NOSYSTEM", "1")],
        cwd: "repo",
        top: "repo",
        expect: &[],
    };
    // git stops at the first bad file: the repository's is never read.
    let (out, err, code) = doctor(&base, &[]);
    assert!(
        out.starts_with("{root}/home/.gitconfig:3: git cannot parse this line ("),
        "{out}"
    );
    assert_eq!(out.lines().count(), 1, "{out}");
    assert_eq!(err, "doctor: 1 file read, 1 finding\n");
    assert_eq!(code, 2);

    let dir = Scenario {
        name: "include of a directory",
        files: &[
            ("home/.gitconfig", "[include]\n\tpath = sub\n"),
            ("home/sub/x", ""),
        ],
        dirs: &["repo"],
        ..base
    };
    let (out, _, code) = doctor(&dir, &[]);
    assert_eq!(
        out,
        "{root}/home/.gitconfig:2: every git command dies here: \
         bad config line 2 in file {root}/home/.gitconfig\n"
    );
    assert_eq!(code, 2);

    let env = Scenario {
        name: "bad GIT_CONFIG_NOSYSTEM",
        env: &[("GIT_CONFIG_NOSYSTEM", "maybe")],
        ..base
    };
    let (_, err, code) = doctor(&env, &[]);
    assert_eq!(
        err,
        "fatal: bad boolean environment value 'maybe' for 'GIT_CONFIG_NOSYSTEM'\n"
    );
    assert_eq!(code, 128);
}

#[test]
fn aliases_git_never_runs() {
    let s = Scenario {
        name: "aliases",
        files: &[
            (
                "home/.gitconfig",
                "[alias]\n\tst = status -sb\n\tstatus = status -sb\n\trepo = log\n\
                 \tlfsx = log\n\thub = log\n[http \"github.com\"]\n\tsslVerify = false\n\
                 [includeIf \"onbranch:refs/heads/main\"]\n\tpath = x\n",
            ),
            ("bin/git-lfsx", "#!/bin/sh\n"),
            ("exec/git-hub", "#!/bin/sh\n"),
            ("exec/git-st", "not a program\n"),
        ],
        dirs: &[],
        env: &[
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("PATH", "{root}/bin"),
            ("GIT_EXEC_PATH", "{root}/exec"),
        ],
        cwd: "home",
        top: "home",
        expect: &[],
    };
    let root = build(&s);
    #[cfg(unix)]
    for p in ["bin/git-lfsx", "exec/git-hub"] {
        use std::os::unix::fs::PermissionsExt;
        let p = root.join(p);
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let out = command(BIN, &s, &root).arg("doctor").output().unwrap();
    let text = String::from_utf8(out.stdout)
        .unwrap()
        .replace(&*root.to_string_lossy(), "{root}");
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(
        text,
        "{root}/home/.gitconfig:3: ShadowedAlias: 'git status' runs git's own command and never this alias\n\
         {root}/home/.gitconfig:4: ShadowedAlias: git 2.52.0 has its own 'repo' command and never runs this alias (git 2.43 did)\n\
         {root}/home/.gitconfig:5: ShadowedAlias: 'git lfsx' runs {root}/bin/git-lfsx and never this alias\n\
         {root}/home/.gitconfig:6: ShadowedAlias: 'git hub' runs {root}/exec/git-hub and never this alias\n\
         {root}/home/.gitconfig:8: IgnoredUrlSection: git cannot parse this http.<url> section's URL and ignores it \
         (invalid URL scheme name or missing '://' suffix; write [http \"https://github.com\"])\n\
         {root}/home/.gitconfig:10: OnbranchPattern: onbranch: pattern that matches no ordinary branch (write main, not refs/heads/main)\n"
    );
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn paths_that_name_nothing() {
    let s = Scenario {
        name: "paths",
        files: &[
            (
                "home/.gitconfig",
                "[core]\n\texcludesFile = ~/.gitignore_global\n\tattributesFile = ~/.gitattributes\n\
                 \thooksPath = ~/hooks\n[blame]\n\tignoreRevsFile = .git-blame-ignore-revs\n\
                 [commit]\n\ttemplate = ~/.gitmessage\n[diff]\n\torderFile = :(optional)~/order\n\
                 [mailmap]\n\tfile = ~no-such-user-xyz/m\n[format]\n\
                 \tsignatureFile = /no-such-dir-xyz/sig\n",
            ),
            ("home/hooks", "not a directory\n"),
            ("home/.gitmessage", "subject\n"),
            ("home/ignore", "*.o\n"),
            ("repo/.git/HEAD", "ref: refs/heads/main\n"),
            (
                "repo/.git/config",
                "[core]\n\texcludesFile = {root}/home/ignore\n",
            ),
        ],
        dirs: &["repo/sub"],
        env: &[("GIT_CONFIG_NOSYSTEM", "1")],
        cwd: "repo/sub",
        top: "repo",
        expect: &[],
    };
    let (out, _, code) = doctor(&s, &[]);
    assert_eq!(
        out,
        "{root}/home/.gitconfig:3: IgnoredPath: core.attributesFile names {root}/home/.gitattributes, \
         which does not exist: git applies none of its attributes, without a word\n\
         {root}/home/.gitconfig:4: IgnoredPath: core.hooksPath names {root}/home/hooks, \
         which is not a directory: git runs no hooks, not even those in .git/hooks, without a word\n\
         {root}/home/.gitconfig:6: MissingPath: blame.ignoreRevsFile names \
         {root}/repo/.git-blame-ignore-revs, which does not exist: git blame dies\n\
         {root}/home/.gitconfig:10: OptionalPath: ':(optional)' is new in git 2.52; older git \
         takes it for part of the path: git diff dies\n\
         {root}/home/.gitconfig:12: MissingPath: git cannot expand '~no-such-user-xyz/m': \
         every command that reads mailmap.file dies\n\
         {root}/home/.gitconfig:14: MissingPath: format.signatureFile names /no-such-dir-xyz/sig, \
         which does not exist: git format-patch dies (git 2.52 and later skip \
         ':(optional)/no-such-dir-xyz/sig')\n"
    );
    assert_eq!(code, 1);
}

#[test]
fn refspec_typo() {
    let s = Scenario {
        name: "refspec",
        files: &[
            ("home/.gitconfig", "[user]\n\tname = x\n"),
            ("repo/.git/HEAD", "ref: refs/heads/main\n"),
            (
                "repo/.git/config",
                "[remote \"origin\"]\n\turl = ../up.git\n\tfetch = +refs/heads/*:refs/remotes/origin\n",
            ),
        ],
        dirs: &[],
        env: &[("GIT_CONFIG_NOSYSTEM", "1")],
        cwd: "repo",
        top: "repo",
        expect: &[],
    };
    let (out, _, code) = doctor(&s, &[]);
    assert_eq!(
        out,
        "{root}/repo/.git/config:3: BadValue: git cannot parse this refspec: git status, branch, \
         fetch and push die: did you mean '+refs/heads/*:refs/remotes/origin/*'?\n"
    );
    assert_eq!(code, 1);
}

#[test]
fn commands_not_installed() {
    let s = Scenario {
        name: "commands",
        files: &[
            (
                "home/.gitconfig",
                "[core]\n\teditor = no-such-editor-xyz --wait\n\tpager = no-such-pager-xyz\n\
                 [gpg]\n\tprogram = signer\n[filter \"lfs\"]\n\
                 \tprocess = no-such-lfs-xyz filter-process\n\trequired = true\n\
                 [filter \"opt\"]\n\tclean = no-such-clean-xyz\n[pager]\n\tlog = false\n\
                 [diff \"nb\"]\n\ttextconv = ~/bin/nbconv\n",
            ),
            ("bin/signer", "#!/bin/sh\n"),
            ("home/bin/nbconv", "#!/bin/sh\n"),
        ],
        dirs: &["exec"],
        env: &[
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("PATH", "{root}/bin"),
            ("GIT_EXEC_PATH", "{root}/exec"),
        ],
        cwd: "home",
        top: "home",
        expect: &[],
    };
    let root = build(&s);
    #[cfg(unix)]
    for p in ["bin/signer", "home/bin/nbconv"] {
        use std::os::unix::fs::PermissionsExt;
        let p = root.join(p);
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let run = |extra: &[(&str, &str)]| {
        let mut c = command(BIN, &s, &root);
        for &(k, v) in extra {
            c.env(k, v);
        }
        let out = c.arg("doctor").output().unwrap();
        String::from_utf8(out.stdout)
            .unwrap()
            .replace(&*root.to_string_lossy(), "{root}")
    };
    let out = run(&[]);
    assert_eq!(
        out,
        "{root}/home/.gitconfig:2: MissingCommand: core.editor runs no-such-editor-xyz, which is \
         not installed (not on PATH): git commit without -m dies\n\
         {root}/home/.gitconfig:3: MissingCommand: core.pager runs no-such-pager-xyz, which is \
         not installed (not on PATH): on a terminal, git 2.52.0 dies in every paged command \
         (log, diff, show); git 2.43 prints an error and the output unpaged\n\
         {root}/home/.gitconfig:7: MissingCommand: filter.lfs.process runs no-such-lfs-xyz, which \
         is not installed (not on PATH): git add and checkout of files with this filter die \
         (filter.<driver>.required)\n"
    );
    // GIT_EDITOR and GIT_PAGER take precedence over the keys.
    let out = run(&[("GIT_EDITOR", "vi"), ("GIT_PAGER", "less")]);
    assert!(
        !out.contains("core.editor") && !out.contains("core.pager"),
        "{out}"
    );
    assert!(out.contains("filter.lfs.process"), "{out}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn commands_git_runs_without_a_shell() {
    let s = Scenario {
        name: "noshell",
        files: &[
            (
                "home/.gitconfig",
                "[gpg]\n\tprogram = signer --batch\n[gpg \"ssh\"]\n\
                 \tprogram = /opt/No Such Dir/ssh-keygen\n\tdefaultKeyCommand = no-such-key-xyz -L\n\
                 [core]\n\tgitProxy = none for example.com\n\
                 \tgitProxy = no-such-proxy-xyz for example.org\n\tgitProxy = signer\n\
                 \taskPass = ~/bin/askpass\n[merge \"x\"]\n\tdriver = no-such-merge-xyz %O %A %B\n",
            ),
            ("bin/signer", "#!/bin/sh\n"),
            ("home/bin/askpass", "#!/bin/sh\n"),
        ],
        dirs: &["exec"],
        env: &[
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("PATH", "{root}/bin"),
            ("GIT_EXEC_PATH", "{root}/exec"),
        ],
        cwd: "home",
        top: "home",
        expect: &[],
    };
    let root = build(&s);
    #[cfg(unix)]
    for p in ["bin/signer", "home/bin/askpass"] {
        use std::os::unix::fs::PermissionsExt;
        let p = root.join(p);
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let run = |extra: &[(&str, &str)]| {
        let mut c = command(BIN, &s, &root);
        for &(k, v) in extra {
            c.env(k, v);
        }
        let out = c.arg("doctor").output().unwrap();
        String::from_utf8(out.stdout)
            .unwrap()
            .replace(&*root.to_string_lossy(), "{root}")
    };
    let out = run(&[]);
    assert_eq!(
        out,
        "{root}/home/.gitconfig:2: LiteralProgram: git runs 'signer --batch' as one program, \
         without a shell, so signing (commit -S, commit.gpgSign, tag -s) dies: set \
         gpg.program to 'signer' alone, or to a script that adds the arguments\n\
         {root}/home/.gitconfig:4: MissingCommand: gpg.ssh.program runs /opt/No Such \
         Dir/ssh-keygen, which is not installed (not on PATH): signing with gpg.format = ssh \
         (commit -S, commit.gpgSign, tag -s) dies\n\
         {root}/home/.gitconfig:5: MissingCommand: gpg.ssh.defaultKeyCommand runs \
         no-such-key-xyz, which is not installed (not on PATH): signing with gpg.format = ssh \
         and no user.signingKey dies\n\
         {root}/home/.gitconfig:8: MissingCommand: core.gitProxy runs no-such-proxy-xyz, which \
         is not installed (not on PATH): fetch, pull and clone of git:// URLs die\n\
         {root}/home/.gitconfig:10: LiteralProgram: git runs '~/bin/askpass' as is, without \
         expanding ~, so fetch and push that need a password ask on the terminal instead, and \
         die without one (an editor's git panel, a script): write the full path\n\
         {root}/home/.gitconfig:12: MissingCommand: merge.x.driver runs no-such-merge-xyz, which \
         is not installed (not on PATH): git merge of files with this merge driver stops with a \
         conflict and leaves this side's version\n"
    );
    // GIT_PROXY_COMMAND takes precedence over core.gitProxy; a signing key
    // means git never runs gpg.ssh.defaultKeyCommand.
    let config = root.join("home/.gitconfig");
    let mut text = std::fs::read_to_string(&config).unwrap();
    text.push_str("[user]\n\tsigningKey = ~/.ssh/id.pub\n");
    std::fs::write(&config, text).unwrap();
    let out = run(&[("GIT_PROXY_COMMAND", "signer")]);
    assert!(
        !out.contains("gitProxy") && !out.contains("defaultKeyCommand"),
        "{out}"
    );
    assert!(out.contains("gpg.ssh.program"), "{out}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn signing_that_cannot_work() {
    let s = Scenario {
        name: "signing",
        files: &[
            (
                "home/.gitconfig",
                "[commit]\n\tgpgSign = true\n[tag]\n\tgpgSign = true\n[gpg]\n\tformat = ssh\n\
                 \tprogram = no-such-gpg\n[gpg \"openpgp\"]\n\tprogram = signer\n",
            ),
            ("bin/signer", "#!/bin/sh\n"),
        ],
        dirs: &["exec"],
        env: &[
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("PATH", "{root}/bin"),
            ("GIT_EXEC_PATH", "{root}/exec"),
        ],
        cwd: "home",
        top: "home",
        expect: &[],
    };
    let root = build(&s);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let p = root.join("bin/signer");
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let run = || {
        let out = command(BIN, &s, &root).arg("doctor").output().unwrap();
        String::from_utf8(out.stdout)
            .unwrap()
            .replace(&*root.to_string_lossy(), "{root}")
    };
    // gpg.openpgp.program comes last, so git never runs gpg.program's
    // missing command; ssh signing needs ssh-keygen and a key.
    let tag = "making a tag dies, even git tag NAME (tag.gpgSign makes every new tag annotated \
               and signed)";
    let no_key = "(\"either user.signingkey or gpg.ssh.defaultKeyCommand needs to be configured\")";
    assert_eq!(
        run(),
        format!(
            "{{root}}/home/.gitconfig:2: MissingCommand: commit.gpgSign = true signs with \
             ssh-keygen (gpg.format = ssh), which is not installed (not on PATH): every git \
             commit dies (\"cannot run ssh-keygen\")\n\
             {{root}}/home/.gitconfig:2: NoSigningKey: commit.gpgSign = true with gpg.format = \
             ssh, and neither user.signingKey nor gpg.ssh.defaultKeyCommand is set: every git \
             commit dies {no_key}\n\
             {{root}}/home/.gitconfig:4: MissingCommand: tag.gpgSign = true signs with \
             ssh-keygen (gpg.format = ssh), which is not installed (not on PATH): {tag} \
             (\"cannot run ssh-keygen\")\n\
             {{root}}/home/.gitconfig:4: NoSigningKey: tag.gpgSign = true with gpg.format = ssh, \
             and neither user.signingKey nor gpg.ssh.defaultKeyCommand is set: {tag} {no_key}\n"
        )
    );
    // openpgp with the default program, gpg, not installed; the program
    // key that comes last is missing.
    let config = root.join("home/.gitconfig");
    std::fs::write(
        &config,
        "[commit]\n\tgpgSign\n[gpg \"openpgp\"]\n\tprogram = signer\n[gpg]\n\tprogram = no-such-gpg\n",
    )
    .unwrap();
    assert_eq!(
        run(),
        "{root}/home/.gitconfig:6: MissingCommand: gpg.program runs no-such-gpg, which is not \
         installed (not on PATH): signing (commit -S, commit.gpgSign, tag -s) dies\n"
    );
    std::fs::write(
        &config,
        "[commit]\n\tgpgSign = yes\n[tag]\n\tgpgSign = false\n",
    )
    .unwrap();
    assert_eq!(
        run(),
        "{root}/home/.gitconfig:2: MissingCommand: commit.gpgSign = true signs with gpg \
         (gpg.format = openpgp, the default), which is not installed (not on PATH): every git \
         commit dies (\"cannot run gpg\")\n"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// merge.tool and diff.tool that git does not know or cannot run
/// (research/gitconfig/tools, FINDINGS.md §27).
#[test]
fn merge_tools() {
    let s = Scenario {
        name: "merge tools",
        files: &[
            ("home/.gitconfig", ""),
            ("bin/code", "#!/bin/sh\n"),
            ("bin/kompare", "#!/bin/sh\n"),
            ("bin/bcomp", "#!/bin/sh\n"),
            ("bin/mine-tool", "#!/bin/sh\n"),
        ],
        dirs: &["exec"],
        env: &[
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("PATH", "{root}/bin"),
            ("GIT_EXEC_PATH", "{root}/exec"),
        ],
        cwd: "home",
        top: "home",
        expect: &[],
    };
    let root = build(&s);
    #[cfg(unix)]
    for p in ["code", "kompare", "bcomp", "mine-tool"] {
        use std::os::unix::fs::PermissionsExt;
        let p = root.join("bin").join(p);
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let config = root.join("home/.gitconfig");
    let run = |text: &str| {
        std::fs::write(&config, text).unwrap();
        let out = command(BIN, &s, &root).arg("doctor").output().unwrap();
        String::from_utf8(out.stdout)
            .unwrap()
            .replace(&*root.to_string_lossy(), "{root}")
    };
    let guess = "then uses the first tool it finds instead (vimdiff, emerge, ...) or stops";
    // A typo, and a tool that is not installed.
    assert_eq!(
        run("[merge]\n\ttool = vimdif\n[diff]\n\ttool = meld\n"),
        format!(
            "{{root}}/home/.gitconfig:2: UnknownTool: merge.tool = vimdif: git knows no such \
             tool and no mergetool.vimdif.cmd is set: git mergetool says \"git config option \
             merge.tool set to unknown tool: vimdif\", {guess}; did you mean 'vimdiff'?\n\
             {{root}}/home/.gitconfig:4: MissingCommand: diff.tool = meld runs meld, which is \
             not installed (not on PATH): git difftool dies (\"The diff tool meld is not \
             available as 'meld'\")\n"
        )
    );
    // git difftool falls back to merge.tool.
    assert_eq!(
        run("[merge]\n\ttool = meld\n"),
        "{root}/home/.gitconfig:2: MissingCommand: merge.tool = meld runs meld, which is not \
         installed (not on PATH): git mergetool and git difftool die (\"The merge tool meld is \
         not available as 'meld'\", \"The diff tool meld is not available as 'meld'\")\n"
    );
    // ... and to mergetool.<tool>.path, where git mergetool never reads
    // difftool.<tool>.path.
    assert_eq!(
        run(
            "[merge]\n\ttool = meld\n[mergetool \"meld\"]\n\tpath = /no/such/meld\n\
             [difftool \"meld\"]\n\tpath = mine-tool\n"
        ),
        "{root}/home/.gitconfig:2: MissingCommand: merge.tool = meld runs /no/such/meld, which \
         is not installed (not on PATH): git mergetool dies (\"The merge tool meld is not \
         available as '/no/such/meld'\")\n"
    );
    // A tool only the other command can use.
    assert_eq!(
        run("[merge]\n\ttool = kompare\n[diff]\n\ttool = tortoisemerge\n"),
        format!(
            "{{root}}/home/.gitconfig:2: UnknownTool: merge.tool = kompare: git mergetool \
             cannot use kompare and no mergetool.kompare.cmd is set: git mergetool says \"git \
             config option merge.tool set to unknown tool: kompare\", {guess}; kompare works \
             only with git difftool (diff.tool)\n\
             {{root}}/home/.gitconfig:4: UnknownTool: diff.tool = tortoisemerge: git difftool \
             cannot use tortoisemerge and no mergetool.tortoisemerge.cmd is set: git difftool \
             says \"git config option diff.tool set to unknown tool: tortoisemerge\", {guess}; \
             tortoisemerge works only with git mergetool (merge.tool)\n"
        )
    );
    // vscode came in git 2.47.
    assert_eq!(
        run("[merge]\n\ttool = vscode\n"),
        "{root}/home/.gitconfig:2: UnknownTool: merge.tool = vscode: git before 2.47 does not \
         know vscode: there git mergetool says \"git config option merge.tool set to unknown \
         tool: vscode\", git difftool says \"git config option diff.tool set to unknown tool: \
         vscode\", then uses the first tool it finds instead or stops; set \
         mergetool.vscode.cmd for older releases\n"
    );
    // Any one of a tool's programs will do, and a tool of one's own is
    // the command's business (MissingCommand checks it).
    assert_eq!(run("[merge]\n\ttool = bc4\n"), "");
    assert_eq!(
        run("[merge]\n\ttool = mine\n[mergetool \"mine\"]\n\tcmd = mine-tool \"$MERGED\"\n"),
        ""
    );
    assert_eq!(
        run("[diff]\n\ttool = Meld\n[difftool \"Meld\"]\n\tcmd = mine-tool\n"),
        ""
    );
    // The same findings for programs and CI.
    std::fs::write(&config, "[merge]\n\ttool = vimdif\n[diff]\n\ttool = meld\n").unwrap();
    let doctor_as = |format: &str| {
        let out = command(BIN, &s, &root)
            .args(["doctor", format])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1));
        String::from_utf8(out.stdout)
            .unwrap()
            .replace(&*root.to_string_lossy(), "{root}")
    };
    let json = doctor_as("--format=json");
    let lines: Vec<&str> = json.lines().collect();
    assert_eq!(lines.len(), 2, "{json}");
    assert!(
        lines[0].starts_with(
            "{\"file\":\"{root}/home/.gitconfig\",\"line\":2,\"kind\":\"UnknownTool\",\
             \"severity\":\"breaks\",\"message\":\"merge.tool = vimdif: git knows no such tool \
             and no mergetool.vimdif.cmd is set: git mergetool says \\\"git config option"
        ),
        "{json}"
    );
    assert!(
        lines[1].starts_with(
            "{\"file\":\"{root}/home/.gitconfig\",\"line\":4,\"kind\":\"MissingCommand\",\
             \"severity\":\"breaks\",\"message\":\"diff.tool = meld runs meld,"
        ),
        "{json}"
    );
    let github = doctor_as("--format=github");
    assert!(
        github.starts_with(
            "::error file={root}/home/.gitconfig,line=2,title=gitconfig UnknownTool::merge.tool \
             = vimdif: git knows"
        ),
        "{github}"
    );
    assert_eq!(github.lines().count(), 2);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn tls_files_and_backend() {
    // research/gitconfig/ssl: what git dies on, and what rescues it.
    let s = Scenario {
        name: "tls",
        files: &[
            (
                "home/.gitconfig",
                "[http]\n\tsslCAInfo = ~/certs/corp-ca.pem\n\tsslBackend = openssl\n\
                 [http \"https://git.example.com\"]\n\tsslCert = ~/certs/me.pem\n\
                 \tsslKey = ~/certs/me.key\n\
                 [http \"https://other.example.com\"]\n\tsslVerify = false\n\
                 \tsslCAInfo = ~/certs/none.pem\n\tsslKey = ~/certs/none.key\n\tsslBackend = gnutls\n\
                 [http \"https://dir.example.com\"]\n\tsslCAInfo = ~/certs\n\
                 \tsslCert = ~/certs/me.pem\n\tsslKey =\n\
                 [http \"https://win.example.com\"]\n\tsslBackend = schannel\n",
            ),
            ("home/certs/me.pem", "certificate\n"),
            // Debian and Ubuntu's git-remote-https links libcurl-gnutls.
            ("exec/git-remote-https", "\u{7f}ELF\0libcurl-gnutls.so.4\0"),
        ],
        dirs: &["noexec"],
        env: &[("GIT_CONFIG_NOSYSTEM", "1")],
        cwd: "home",
        top: "home",
        expect: &[],
    };
    let root = build(&s);
    let run = |extra: &[(&str, &str)]| {
        let mut c = command(BIN, &s, &root);
        for &(k, v) in extra {
            c.env(k, subst(v, &root));
        }
        let out = c.arg("doctor").output().unwrap();
        let text = String::from_utf8(out.stdout)
            .unwrap()
            .replace(&*root.to_string_lossy(), "{root}");
        (text, out.status.code().unwrap())
    };
    let effect = |k: &str| gitconfig::lint::path_key(k.as_bytes()).unwrap().effect;
    let (ca, key) = (effect("http.sslCAInfo"), effect("http.sslKey"));
    let backend = |line: usize, key: &str, name: &str, why: &str| {
        format!(
            "{{root}}/home/.gitconfig:{line}: UnsupportedBackend: {key} = {name}, but {why}: every \
             http and https fetch, pull, push and clone dies (\"Unsupported SSL backend \
             '{name}'\"), though git's documentation says the setting is then ignored\n"
        )
    };
    let gnutls = "this machine's git has libcurl with GnuTLS alone ({root}/exec/git-remote-https \
                  links libcurl-gnutls), so only gnutls works";
    let (out, code) = run(&[("GIT_EXEC_PATH", "{root}/exec")]);
    let want = [
        format!(
            "{{root}}/home/.gitconfig:2: MissingPath: http.sslCAInfo names \
             {{root}}/home/certs/corp-ca.pem, which does not exist: {ca} (git 2.52 and later skip \
             ':(optional)~/certs/corp-ca.pem')\n"
        ),
        backend(3, "http.sslBackend", "openssl", gnutls),
        format!(
            "{{root}}/home/.gitconfig:6: MissingPath: http.https://git.example.com.sslKey names \
             {{root}}/home/certs/me.key, which does not exist: {key} (git 2.52 and later skip \
             ':(optional)~/certs/me.key')\n"
        ),
        // other.example.com: no verification, no certificate, gnutls.
        format!(
            "{{root}}/home/.gitconfig:13: MissingPath: http.https://dir.example.com.sslCAInfo \
             names {{root}}/home/certs, which is a directory: {ca}\n"
        ),
        format!(
            "{{root}}/home/.gitconfig:15: MissingPath: http.https://dir.example.com.sslKey is \
             empty: {key}\n"
        ),
        backend(
            17,
            "http.https://win.example.com.sslBackend",
            "schannel",
            gnutls,
        ),
    ]
    .concat();
    assert_eq!(out, want);
    assert_eq!(code, 1);
    // The environment wins over the files; without libcurl-gnutls only
    // schannel (Windows' own) is known not to work here.
    let (out, _) = run(&[
        ("GIT_EXEC_PATH", "{root}/noexec"),
        ("GIT_SSL_NO_VERIFY", "1"),
        ("GIT_SSL_KEY", "{root}/home/certs/me.pem"),
    ]);
    let schannel = if cfg!(windows) {
        String::new()
    } else {
        backend(
            17,
            "http.https://win.example.com.sslBackend",
            "schannel",
            "schannel is Windows' own TLS library, which no libcurl here has",
        )
    };
    assert_eq!(out, schannel);
    // A certificate from the environment makes every key count.
    let (out, _) = run(&[
        ("GIT_EXEC_PATH", "{root}/noexec"),
        ("GIT_SSL_NO_VERIFY", "1"),
        ("GIT_SSL_CERT", "{root}/home/certs/me.pem"),
    ]);
    assert!(
        out.contains(".gitconfig:10: MissingPath: http.https://other.example.com.sslKey"),
        "{out}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn tls_proxy_pins_and_cookies() {
    let s = Scenario {
        name: "tls proxy",
        files: &[(
            "home/.gitconfig",
            "[http]\n\tproxy = https://proxy.example:3128\n\
             \tproxySSLCAInfo = ~/certs/proxy-ca.pem\n\tproxySSLCert = {root}/certs/none.pem\n\
             \tproxySSLKey = {root}/certs/none.key\n\tpinnedPubkey = sha256//AAAA=\n\
             \tcookieFile = ~/.gitcookies\n[http \"https://git.example.com\"]\n\
             \tpinnedPubkey = ~/certs/pin.pem\n\tcookieFile = -\n",
        )],
        dirs: &[],
        env: &[("GIT_CONFIG_NOSYSTEM", "1")],
        cwd: "home",
        top: "home",
        expect: &[],
    };
    let root = build(&s);
    let run = |extra: &[(&str, &str)]| {
        let mut c = command(BIN, &s, &root);
        for &(k, v) in extra {
            c.env(k, subst(v, &root));
        }
        let out = c.arg("doctor").output().unwrap();
        String::from_utf8(out.stdout)
            .unwrap()
            .replace(&*root.to_string_lossy(), "{root}")
    };
    let effect = |k: &str| gitconfig::lint::path_key(k.as_bytes()).unwrap().effect;
    let want = format!(
        "{{root}}/home/.gitconfig:3: LiteralPath: git passes http.proxySSLCAInfo to libcurl as \
         written, though its documentation calls it a pathname: '~/certs/proxy-ca.pem' is not \
         expanded and names no file: {}; write the full path\n\
         {{root}}/home/.gitconfig:4: MissingPath: http.proxySSLCert names {{root}}/certs/none.pem, \
         which does not exist: {}\n\
         {{root}}/home/.gitconfig:5: MissingPath: http.proxySSLKey names {{root}}/certs/none.key, \
         which does not exist: {}\n\
         {{root}}/home/.gitconfig:7: IgnoredPath: http.cookieFile names {{root}}/home/.gitcookies, \
         which does not exist: git sends none of its cookies, without a word\n\
         {{root}}/home/.gitconfig:9: MissingPath: http.https://git.example.com.pinnedPubkey names \
         {{root}}/home/certs/pin.pem, which does not exist: {} (git 2.52 and later skip \
         ':(optional)~/certs/pin.pem')\n",
        effect("http.proxySSLCAInfo"),
        effect("http.proxySSLCert"),
        effect("http.proxySSLKey"),
        effect("http.pinnedPubkey"),
    );
    assert_eq!(run(&[]), want);
    // The environment's certificate and key replace the files.
    let out = run(&[
        ("GIT_PROXY_SSL_CERT", "{root}/home/.gitconfig"),
        ("GIT_PROXY_SSL_KEY", "{root}/home/.gitconfig"),
    ]);
    assert!(!out.contains("MissingPath: http.proxySSL"), "{out}");
    assert!(
        out.contains(":3: LiteralPath") && out.contains(":9: MissingPath"),
        "{out}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn init_keys_and_platform_values() {
    // research/gitconfig/initkeys: git init writes core.fileMode into each
    // repository; a global core.symlinks, core.ignoreCase or core.autocrlf
    // applies.
    let global = "[core]\n\tfileMode = false\n\tsymlinks = false\n\tignoreCase = true\n\
                  \tautocrlf = true\n";
    let scenario = |name: &'static str, repo_config: &'static str| Scenario {
        name,
        files: Box::leak(Box::new([
            ("home/.gitconfig", global),
            ("repo/.git/HEAD", "ref: refs/heads/main\n"),
            ("repo/.git/config", repo_config),
        ])),
        dirs: &[],
        env: &[("GIT_CONFIG_NOSYSTEM", "1")],
        cwd: "repo",
        top: "repo",
        expect: &[],
    };
    // What git init writes on Linux.
    let s = scenario(
        "init keys",
        "[core]\n\trepositoryformatversion = 0\n\tfilemode = true\n\tbare = false\n\
         \tlogallrefupdates = true\n",
    );
    let root = build(&s);
    // The same test doctor makes: the directory's name in the other case.
    let sensitive = !root.join("REPO").exists();
    let _ = std::fs::remove_dir_all(&root);
    let (out, _, code) = doctor(&s, &[]);
    let mut want = String::from(
        "{root}/home/.gitconfig:2: WrongScope: core.fileMode in the global config never applies \
         in a repository git made: git init and git clone write core.fileMode into every \
         repository's config, which wins; set it in the repository (git config core.fileMode \
         ...)\n",
    );
    if cfg!(unix) {
        want += "{root}/home/.gitconfig:3: PlatformMismatch: core.symlinks = false, but this \
                 system has symbolic links: git checks out symbolic links as plain files that \
                 hold the link's target\n";
    }
    if sensitive {
        want += "{root}/home/.gitconfig:4: PlatformMismatch: core.ignoreCase = true, but the file \
                 system here tells upper and lower case apart: git takes names that differ only \
                 in case for one file: an untracked readme beside a tracked README is never \
                 shown\n";
    }
    if !cfg!(windows) {
        want += "{root}/home/.gitconfig:5: PlatformMismatch: core.autocrlf = true, but text files \
                 here end lines with LF (true is Windows' setting; input or false keeps LF): git \
                 writes CRLF line endings into every text file it checks out\n";
    }
    assert_eq!(out, want);
    assert_eq!(code, 1);
    // The repository's own values win.
    let s = scenario(
        "init keys overridden",
        "[core]\n\tfilemode = true\n\tsymlinks = true\n\tignorecase = false\n\
         \tautocrlf = input\n",
    );
    let (out, _, _) = doctor(&s, &[]);
    assert!(!out.contains("PlatformMismatch"), "{out}");
}

#[test]
fn valueless_crash() {
    let s = Scenario {
        name: "valueless",
        files: &[
            ("home/.gitconfig", "[trace2]\n\tnormalTarget\n"),
            ("repo/.git/HEAD", "ref: refs/heads/main\n"),
            (
                "repo/.git/config",
                "[remote \"origin\"]\n\turl = ../up.git\n\tfollowRemoteHEAD\n",
            ),
        ],
        dirs: &[],
        env: &[("GIT_CONFIG_NOSYSTEM", "1")],
        cwd: "repo",
        top: "repo",
        expect: &[],
    };
    let (out, _, code) = doctor(&s, &[]);
    assert_eq!(
        out,
        "{root}/home/.gitconfig:2: ValuelessCrash: no '=': git 2.43 crashes (SIGSEGV) in every \
         command; git 2.52.0 dies instead (error: missing value for 'trace2.normaltarget'); give \
         it a value or remove the line\n\
         {root}/repo/.git/config:3: ValuelessCrash: no '=': git 2.52.0 crashes (SIGSEGV) in git \
         status, git branch, git remote, git fetch and 10 more (git 2.43 does not crash); give it \
         a value or remove the line\n"
    );
    assert_eq!(code, 1);
}

#[test]
fn keys_in_the_wrong_file() {
    let s = Scenario {
        name: "scopes",
        files: &[
            (
                "home/.gitconfig",
                "[safe]\n\tdirectory = *\n[core]\n\tworktree = /elsewhere\n",
            ),
            ("repo/.git/HEAD", "ref: refs/heads/main\n"),
            (
                "repo/.git/config",
                "[core]\n\tbare = false\n[safe]\n\tdirectory = *\n[trace2]\n\
                 \teventTarget = /tmp/trace\n[include]\n\tpath = more\n",
            ),
            ("repo/.git/more", "[extensions]\n\tobjectFormat = sha256\n"),
        ],
        dirs: &[],
        env: &[("GIT_CONFIG_NOSYSTEM", "1")],
        cwd: "repo",
        top: "repo",
        expect: &[],
    };
    let (out, _, code) = doctor(&s, &[]);
    assert_eq!(
        out,
        "{root}/home/.gitconfig:4: WrongScope: core.worktree names the work tree, but git reads \
         it only from the repository's own config and config.worktree, not from a file they \
         include: in the global config it has no effect\n\
         {root}/repo/.git/config:4: WrongScope: safe.directory lets git work in a repository \
         someone else owns, but git reads it only from the system and global config and the \
         command line (a repository cannot vouch for itself): in the repository's config it has \
         no effect\n\
         {root}/repo/.git/config:6: WrongScope: trace2.eventtarget sets up trace2 tracing, but \
         git reads it only from the system and global config, which git reads before it finds \
         the repository (not even from git -c): in the repository's config it has no effect\n\
         {root}/repo/.git/more:2: WrongScope: extensions.objectformat turns on a repository \
         extension, but git reads it only from the repository's own config, not from \
         config.worktree or a file it includes: in a file the repository's config includes it \
         has no effect\n"
    );
    assert_eq!(code, 1);
}

#[test]
fn insteadof_rules() {
    let s = Scenario {
        name: "insteadof",
        files: &[
            (
                "home/.gitconfig",
                "[url \"git@github.com:\"]\n\tinsteadOf = https://github.com/\n\
                 [url \"git@gitlab.com:\"]\n\tpushInsteadOf =\n",
            ),
            ("repo/.git/HEAD", "ref: refs/heads/main\n"),
            (
                "repo/.git/config",
                "[url \"https://github.com/\"]\n\tinsteadOf = https://github.com/\n\
                 [remote \"origin\"]\n\turl = https://github.com/o/r\n",
            ),
        ],
        dirs: &[],
        env: &[("GIT_CONFIG_NOSYSTEM", "1")],
        cwd: "repo",
        top: "repo",
        expect: &[],
    };
    let (out, _, code) = doctor(&s, &[]);
    assert_eq!(
        out,
        "{root}/home/.gitconfig:4: RewritesEveryUrl: empty pushInsteadOf matches every URL: git \
         pushes https://example.com/r to 'git@gitlab.com:https://example.com/r' unless a longer \
         prefix matches\n\
         {root}/repo/.git/config:2: ShadowedInsteadOf: url.git@github.com:.insteadOf in \
         {root}/home/.gitconfig:2 has the same prefix and git meets that base first: git never \
         uses this rule\n"
    );
    assert_eq!(code, 1);
}

#[test]
fn credential_helpers_not_installed() {
    let s = Scenario {
        name: "credential helpers",
        files: &[
            (
                "home/.gitconfig",
                "[credential]\n\thelper = osxkeychain\n\thelper = cache --timeout=60\n\
                 \thelper = !gh auth git-credential\n\thelper = !no-such-tool-xyz get\n\
                 \thelper = /no/such/helper\n\thelper =\n\
                 [credential \"https://example.com\"]\n\thelper = installed --flag\n\
                 \thelper = manager\n",
            ),
            ("bin/gh", "#!/bin/sh\n"),
            ("exec/git-credential-installed", "#!/bin/sh\n"),
        ],
        dirs: &[],
        env: &[
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("PATH", "{root}/bin"),
            ("GIT_EXEC_PATH", "{root}/exec"),
        ],
        cwd: "home",
        top: "home",
        expect: &[],
    };
    let root = build(&s);
    #[cfg(unix)]
    for p in ["bin/gh", "exec/git-credential-installed"] {
        use std::os::unix::fs::PermissionsExt;
        let p = root.join(p);
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let out = command(BIN, &s, &root).arg("doctor").output().unwrap();
    let out = String::from_utf8(out.stdout)
        .unwrap()
        .replace(&*root.to_string_lossy(), "{root}");
    let note = |line: u32, key: &str, cmd: &str, why: &str| {
        format!(
            "{{root}}/home/.gitconfig:{line}: MissingHelper: {key} runs '{cmd}', which is not \
             installed: each time git asks it for a password {why}, and goes on with the next \
             helper\n"
        )
    };
    assert_eq!(
        out,
        [
            note(
                2,
                "credential.helper",
                "git credential-osxkeychain get",
                "git says \"git: 'credential-osxkeychain' is not a git command\""
            ),
            note(
                5,
                "credential.helper",
                "no-such-tool-xyz get get",
                "the shell says 'no-such-tool-xyz: not found'"
            ),
            note(
                6,
                "credential.helper",
                "/no/such/helper get",
                "the shell says '/no/such/helper: not found'"
            ),
            note(
                10,
                "credential.https://example.com.helper",
                "git credential-manager get",
                "git says \"git: 'credential-manager' is not a git command\""
            ),
        ]
        .concat()
    );
}

/// `lint` and `doctor` take linear time in the findings they explain and
/// the entries they look at: each runs at n and 4n entries of shapes that
/// went quadratic (an explanation that searched the whole file for its
/// line, notes that counted lines from the start, a program search that
/// redid its setup for every helper).
#[test]
fn cli_linear_time() {
    type Shape = fn(usize) -> String;
    let shapes: [(&str, Shape); 4] = [
        ("shadowed insteadOf", |n| {
            (0..n)
                .map(|i| {
                    format!(
                        "[url \"https://b{}.example/\"]\n\tinsteadOf = x{}\n",
                        i % 2,
                        i / 2
                    )
                })
                .collect()
        }),
        ("bad values", |n| {
            format!("[core]\n{}", "\tbare = maybe\n".repeat(n))
        }),
        ("credential helpers", |n| {
            (0..n)
                .map(|i| format!("[credential \"https://h{i}.example\"]\n\thelper = h{i}\n"))
                .collect()
        }),
        ("gitProxy", |n| {
            let p: String = (0..n)
                .map(|i| format!("\tgitProxy = p{i} for e{i}.example\n"))
                .collect();
            format!("[core]\n{p}")
        }),
    ];
    let root = root_for("linear");
    std::fs::create_dir_all(root.join("home")).unwrap();
    for (name, shape) in shapes {
        // lint has nothing to say about helpers and proxies: doctor looks
        // for their programs.
        let cmds: &[&str] = if name.starts_with("shadowed") || name == "bad values" {
            &["lint", "doctor"]
        } else {
            &["doctor"]
        };
        for &cmd in cmds {
            let time = |n: usize| {
                let config = root.join("home/.gitconfig");
                std::fs::write(&config, shape(n)).unwrap();
                let mut c = Command::new(BIN);
                c.current_dir(root.join("home"))
                    .env_clear()
                    .env("PATH", "/nonexistent")
                    .env("HOME", root.join("home"))
                    .env("GIT_CONFIG_NOSYSTEM", "1")
                    .env("GIT_CEILING_DIRECTORIES", &root);
                if cmd == "lint" {
                    c.arg("lint").arg(&config);
                } else {
                    c.args(["doctor", "--all"]);
                }
                let t = std::time::Instant::now();
                let out = c.output().unwrap();
                let lines = out.stdout.iter().filter(|&&b| b == b'\n').count();
                (t.elapsed().as_secs_f64(), lines)
            };
            let n = 8_000;
            let (small, _) = time(n);
            let (large, lines) = time(4 * n);
            println!(
                "linear time: {cmd} {name}: {} entries, {lines} lines out in {:.0} ms, {:.1}x the time of a quarter",
                4 * n,
                large * 1e3,
                large / small
            );
            assert!(lines >= 4 * n / 2, "{cmd} {name}: {lines} lines");
            assert!(
                large < 10.0 * small + 0.1,
                "{cmd} {name}: {small:.3}s, then {large:.3}s at 4x"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn commit_identity() {
    // research/gitconfig/identity: author.* and committer.* win over user.*
    // from any file; with only author.email the committer's email is
    // empty, with only author.name git commit dies.
    let scenario = |name: &'static str, global: &'static str, repo_config: &'static str| Scenario {
        name,
        files: Box::leak(Box::new([
            ("home/.gitconfig", global),
            ("repo/.git/HEAD", "ref: refs/heads/main\n"),
            ("repo/.git/config", repo_config),
        ])),
        dirs: &[],
        env: &[("GIT_CONFIG_NOSYSTEM", "1")],
        cwd: "repo",
        top: "repo",
        expect: &[],
    };
    let user = "[user]\n\tname = Ann\n\temail = ann@home.example\n";
    let shadowed = scenario(
        "identity shadowed",
        "[user]\n\tname = Ann\n\temail = ann@home.example\n[author]\n\temail = old@home.example\n",
        "[user]\n\temail = ann@work.example\n",
    );
    let (out, _, code) = doctor(&shadowed, &[]);
    assert_eq!(
        out,
        "{root}/home/.gitconfig:5: ShadowedIdent: author.email = old@home.example wins over \
         user.email = ann@work.example in {root}/repo/.git/config, though git reads that file \
         later: commits here get old@home.example as author email; remove author.email or set \
         it there too\n"
    );
    assert_eq!(code, 1);
    // In the same file, or read later, author.email is meant to win.
    for (name, global, repo) in [
        (
            "identity same file",
            user,
            "[user]\n\temail = ann@work.example\n[author]\n\temail = a@b\n",
        ),
        (
            "identity author later",
            user,
            "[author]\n\temail = ann@work.example\n",
        ),
        (
            "identity author emptied",
            "[user]\n\tname = Ann\n[author]\n\temail = old@home.example\n",
            "[user]\n\temail = ann@work.example\n[author]\n\temail =\n",
        ),
    ] {
        let (out, _, _) = doctor(&scenario(name, global, repo), &[]);
        assert!(
            !out.contains("Ident") && !out.contains("EmptyEmail"),
            "{name}: {out}"
        );
    }
    let (out, _, _) = doctor(
        &scenario(
            "identity half email",
            "[user]\n\tname = Ann\n[author]\n\temail = ann@home.example\n",
            "",
        ),
        &[],
    );
    assert_eq!(
        out,
        "{root}/home/.gitconfig:4: EmptyEmail: author.email without user.email: git takes the \
         committer's email from committer.email or user.email only: every commit gets an empty \
         committer email (<>)\n"
    );
    let (out, _, _) = doctor(
        &scenario(
            "identity half name",
            "[user]\n\temail = ann@home.example\n[author]\n\tname = Ann\n",
            "",
        ),
        &[],
    );
    assert_eq!(
        out,
        "{root}/home/.gitconfig:4: IdentDies: author.name without user.name: git takes the \
         committer's name from committer.name or user.name only: git commit dies (\"empty ident \
         name (for <ann@home.example>) not allowed\")\n"
    );
    let only = "[user]\n\tname = Ann\n\tuseConfigOnly = true\n";
    let (out, _, _) = doctor(&scenario("identity config only", only, ""), &[]);
    assert_eq!(
        out,
        "{root}/home/.gitconfig:3: IdentDies: user.useConfigOnly is set and no file sets \
         user.email for this repository: git commit dies (\"no email was given and \
         auto-detection is disabled\"); set it here (git config user.email ...)\n"
    );
    let (out, _, _) = doctor(
        &scenario(
            "identity config only, set",
            only,
            "[user]\n\temail = ann@work.example\n",
        ),
        &[],
    );
    assert_eq!(out, "");
}
