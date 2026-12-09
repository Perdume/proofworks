//! Credential helpers per URL, against git itself.
//!
//! research/gitconfig/credential/probe.py wrote 4,176 configs as the global
//! config (each of 48 `credential.<url>.helper` patterns alone against 24
//! URLs, then 3,000 random lists of up to six `helper`, `username`,
//! `useHttpPath` and other entries, valueless ones included) and recorded,
//! for `printf 'url=URL\n\n' | git credential fill`, which helpers git ran
//! with which protocol/host/path/username lines, and what git printed
//! before it gave up prompting. gitconfig::credential must predict all of
//! it, for git 2.43 and 2.52.0.

use gitconfig::credential::{ConfigError, Settings, settings};
use gitconfig::parse;

const RECORDS: [(&str, &str); 2] = [
    (
        "2.43",
        include_str!("../../../research/gitconfig/credential/credential-git-2.43.tsv"),
    ),
    (
        "2.52.0",
        include_str!("../../../research/gitconfig/credential/credential-git-2.52.tsv"),
    ),
];

fn unhex(s: &str) -> String {
    let b: Vec<u8> = (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect();
    String::from_utf8(b).unwrap()
}

fn quote(v: &str) -> String {
    format!("\"{}\"", v.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The config the probe wrote, with each helper's value as written (`hK`)
/// in place of the logging script that stood for it.
fn config(entries: &str) -> String {
    let mut out = String::new();
    for e in entries.split(';') {
        let f: Vec<&str> = e.split(':').collect();
        out += &match f[0] {
            "-" => "[credential]\n".to_string(),
            p => format!("[credential {}]\n", quote(&unhex(p))),
        };
        let name = unhex(f[1]);
        out += &match f[2] {
            "-" => format!("\t{name}\n"),
            v => format!("\t{name} = {}\n", quote(&unhex(v))),
        };
    }
    out
}

/// What git prints and runs according to the model, in the record's terms.
fn predict(s: &Settings) -> (String, Vec<String>, Vec<String>) {
    if s.complete {
        return ("0".into(), vec![], vec![]);
    }
    let r = &s.request;
    let calls = s
        .helpers
        .iter()
        .map(|e| {
            let mut call = e.value_str().unwrap().to_string();
            let mut field = |k: &str, v: &Option<Vec<u8>>| {
                if let Some(v) = v {
                    call += &format!("+{k}={}", String::from_utf8_lossy(v));
                }
            };
            field("protocol", &r.protocol);
            field("host", &r.host);
            field("path", &r.path);
            field("username", &r.username);
            call
        })
        .collect();
    let (what, desc) = s.prompt();
    let err = format!(
        "fatal: could not read {what} for '{}': terminal prompts disabled",
        String::from_utf8_lossy(&desc)
    );
    ("128".into(), calls, vec![err])
}

#[test]
fn records() {
    let mut summary = Vec::new();
    for (version, tsv) in RECORDS {
        let mut checked = 0;
        let (mut runs, mut partial, mut globs) = (0, 0, 0);
        let mut wrong = Vec::new();
        for line in tsv.lines().filter(|l| !l.starts_with('#')) {
            let f: Vec<&str> = line.split('\t').collect();
            let text = config(f[0]);
            let url = unhex(f[1]);
            let calls: Vec<String> = f[3]
                .split(',')
                .filter(|c| !c.is_empty())
                .map(|c| c.split('+').map(unhex).collect::<Vec<_>>().join("+"))
                .collect();
            let err: Vec<String> = f[4]
                .split(',')
                .filter(|x| !x.is_empty())
                .map(unhex)
                .collect();
            runs += calls.len();
            let got = (f[2].to_string(), calls, err);
            let cfg = parse(text.as_bytes()).unwrap();
            // lint's CredentialGlob: git never ran a helper such an entry
            // names.
            for finding in gitconfig::lint::lint(text.as_bytes()).unwrap() {
                if finding.hazard != gitconfig::lint::Hazard::CredentialGlob {
                    continue;
                }
                let e = cfg
                    .entries()
                    .iter()
                    .find(|e| e.line() == finding.line)
                    .unwrap();
                if let Some(v) = e
                    .value_str()
                    .filter(|v| e.name() == b"helper" && !v.is_empty())
                {
                    globs += 1;
                    assert!(
                        !got.1.iter().any(|c| c.split('+').next() == Some(v)),
                        "git {version} ran {v}:\n{text}{url}"
                    );
                }
            }
            let want = match settings(&cfg, &url).expect("probe URLs parse") {
                Ok(s) => {
                    partial += s
                        .applied
                        .iter()
                        .filter(|(_, m)| *m == gitconfig::credential::Matched::Partial)
                        .count();
                    predict(&s)
                }
                Err(ConfigError::MissingValue(e)) => {
                    let name = e.name();
                    let key = String::from_utf8_lossy(e.key());
                    (
                        "128".into(),
                        vec![],
                        vec![
                            format!(
                                "error: missing value for 'credential.{}'",
                                String::from_utf8_lossy(name)
                            ),
                            format!(
                                "fatal: bad config variable '{key}' in file 'W/global' at line {}",
                                e.line()
                            ),
                        ],
                    )
                }
                Err(ConfigError::BadBool(e)) => (
                    "128".into(),
                    vec![],
                    vec![format!(
                        "fatal: bad boolean config value '{}' for 'credential.{}'",
                        e.value_str().unwrap(),
                        String::from_utf8_lossy(e.name())
                    )],
                ),
            };
            if want != got {
                wrong.push(format!("{text}{url}\n  git:   {got:?}\n  model: {want:?}"));
            }
            checked += 1;
        }
        assert!(
            wrong.is_empty(),
            "git {version}: {} of {checked} differ, e.g.\n{}",
            wrong.len(),
            wrong[..wrong.len().min(6)].join("\n")
        );
        assert_eq!(checked, 4176, "git {version}");
        summary.push(format!(
            "git {version}: {checked} cases, {runs} helper runs, {partial} partial-URL \
             matches, {globs} CredentialGlob helpers never run"
        ));
    }
    eprintln!("credential helpers: {}", summary.join("; "));
}

const DEMO: &str = "\
[credential]
\tusername = alice
[credential \"github.com\"]
\thelper = cache --timeout=3600
[credential \"https://github.com\"]
\thelper =
\thelper = manager
[credential \"https://github.com/org/repo\"]
\thelper = store
[credential \"alice@github.com\"]
\thelper = !gh auth git-credential
[credential \"https://alice@github.com\"]
\thelper = osxkeychain
[credential \"GitHub.com\"]
\tuseHttpPath = true
[credential \"*.github.com\"]
\thelper = store
";

#[test]
fn near_misses() {
    use gitconfig::credential::Miss;
    let cfg = parse(DEMO.as_bytes()).unwrap();
    let s = settings(&cfg, "https://github.com/org/repo.git")
        .unwrap()
        .unwrap();
    let missed: Vec<(&str, Miss)> = s
        .missed
        .iter()
        .map(|(e, m)| (std::str::from_utf8(e.key()).unwrap(), *m))
        .collect();
    assert_eq!(
        missed,
        [
            ("credential.https://github.com/org/repo.helper", Miss::Path),
            (
                "credential.https://alice@github.com.helper",
                Miss::UserNotInUrl
            ),
            ("credential.GitHub.com.usehttppath", Miss::HostCase),
        ]
    );
    let cfg = parse(
        b"[credential \"http://h\"]\n\thelper = a\n[credential \"https://h:8443\"]\n\thelper = b\n\
          [credential \"https://bob@h\"]\n\thelper = c\n[credential \"h:443\"]\n\thelper = d\n\
          [credential \"ftp://h\"]\n\thelper = e\n[credential \"bob@h\"]\n\thelper = f\n\
          [credential \"h/x\"]\n\thelper = g\n[credential \"https://other\"]\n\thelper = h\n",
    )
    .unwrap();
    let s = settings(&cfg, "https://ann@h/repo").unwrap().unwrap();
    let missed: Vec<Miss> = s.missed.iter().map(|(_, m)| *m).collect();
    use Miss::*;
    assert_eq!(missed, [Scheme, Port, User, Port, Scheme, User, Path]);
}

/// An empty directory, for PATH and GIT_EXEC_PATH: no helper is installed.
fn nothing_installed() -> std::path::PathBuf {
    let d = std::env::temp_dir().join("gitconfig-credential-empty-path");
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn run(args: &[&str], env: &[(&str, &std::path::Path)]) -> (i32, String, String) {
    let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_gitconfig"));
    cmd.args(args);
    cmd.env("PATH", nothing_installed())
        .env("GIT_EXEC_PATH", nothing_installed());
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.output().unwrap();
    (
        out.status.code().unwrap(),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

#[test]
fn cli() {
    let dir = std::env::temp_dir().join(format!("gitconfig-credential-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("demo.cfg");
    std::fs::write(&file, DEMO).unwrap();
    let f = file.to_str().unwrap();
    let (code, out, _) = run(&["credential", "https://github.com/org/repo.git", f], &[]);
    assert_eq!(code, 0);
    assert_eq!(
        out,
        format!(
            "\
helpers, in the order git asks them:
  1. git credential-manager get
     (credential.https://github.com.helper, {f}:7)
     not installed: git says \"git: 'credential-manager' is not a git command\", and git goes on with the next
  2. gh auth git-credential get
     (credential.alice@github.com.helper, {f}:11) (partial URL, compared field by field)
     not installed: the shell says 'gh: not found', and git goes on with the next
cleared by an empty helper value:
  cache --timeout=3600 (credential.github.com.helper, {f}:4) (partial URL)
     cleared by credential.https://github.com.helper, {f}:6
username: alice (credential.username, {f}:2)
path: not sent ('org/repo.git' only selects entries; credential.useHttpPath sends it)
if no helper answers, git asks: Password for 'https://alice@github.com'
cargo (git2-rs) runs other helpers, unless net.git-fetch-with-cli = true:
  1. git credential-manager get
     (credential.https://github.com.helper, {f}:7)
  (it reads only credential.<URL as written>.helper, credential.<scheme>://<host>.helper and credential.helper, one value each)
entries for this host that do not apply:
  credential.https://github.com/org/repo.helper, {f}:9 (the path does not cover this URL's)
  credential.https://alice@github.com.helper, {f}:13 (names a user the URL lacks; credential.username does not count here)
  credential.GitHub.com.usehttppath, {f}:15 (a partial URL, compared case-sensitively)
"
        )
    );
    // Without FILE: the files git reads (here only the global one).
    let home = dir.join("home");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        home.join(".gitconfig"),
        "[credential \"https://example.com\"]\n\tuseHttpPath = true\n\thelper = store\n",
    )
    .unwrap();
    let env = [
        ("HOME", home.as_path()),
        ("GIT_CONFIG_NOSYSTEM", std::path::Path::new("1")),
        ("XDG_CONFIG_HOME", dir.as_path()),
        ("GIT_CEILING_DIRECTORIES", dir.as_path()),
    ];
    let (code, out, _) = run(&["credential", "https://user:pw@example.com/x"], &env);
    assert_eq!(
        (code, out.as_str()),
        (
            0,
            "the URL has a user name and a password: git asks no helper and reads no credential config\n"
        )
    );
    let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_gitconfig"));
    cmd.args(["credential", "https://example.com/a/b/"])
        .current_dir(&dir);
    for (k, v) in env {
        cmd.env(k, v);
    }
    for k in [
        "GIT_CONFIG_GLOBAL",
        "GIT_CONFIG_SYSTEM",
        "GIT_DIR",
        "GIT_CONFIG_COUNT",
    ] {
        cmd.env_remove(k);
    }
    let out = cmd.output().unwrap();
    let g = home.join(".gitconfig");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        format!(
            "\
helpers, in the order git asks them:
  1. git credential-store get
     (credential.https://example.com.helper, {}:3)
username: none
path: sent ('a/b')
if no helper answers, git asks: Username for 'https://example.com/a/b'
",
            g.display()
        )
    );
    // git's own errors.
    std::fs::write(&file, "[credential \"https://example.com\"]\n\thelper\n").unwrap();
    let (code, out, err) = run(&["credential", "https://example.com/x", f], &[]);
    assert_eq!((code, out.as_str()), (128, ""));
    assert_eq!(
        err,
        format!(
            "error: missing value for 'credential.helper'\nfatal: bad config variable \
             'credential.https://example.com.helper' in file '{f}' at line 2\n"
        )
    );
    // ... only when the entry applies.
    let (code, _, _) = run(&["credential", "https://example.org/x", f], &[]);
    assert_eq!(code, 0);
    std::fs::write(&file, "[credential]\n\tuseHttpPath = maybe\n").unwrap();
    let (code, _, err) = run(&["credential", "https://example.org/x", f], &[]);
    assert_eq!(code, 128);
    assert_eq!(
        err,
        "fatal: bad boolean config value 'maybe' for 'credential.usehttppath'\n"
    );
    let (code, _, err) = run(&["credential", "example.org/x", f], &[]);
    assert_eq!(
        (code, err.as_str()),
        (
            128,
            "fatal: credential url cannot be parsed: example.org/x\n"
        )
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// git2-rs, as cargo asks it: research/gitconfig/credential/git2.py replayed
/// the cases through `git2::Cred::credential_helper`.
#[test]
fn git2_records() {
    let tsv = include_str!("../../../research/gitconfig/credential/credential-git2-0.21.0.tsv");
    let (mut checked, mut wrong) = (0, Vec::new());
    // Of the git cases where git or git2 runs a helper (a URL with a
    // password aside: git asks no helper then, and libgit2 uses the URL's
    // password before it calls cargo): how many git2 runs alike.
    let (mut some, mut alike, mut none) = (0, 0, 0);
    let git: Vec<&str> = RECORDS[1]
        .1
        .lines()
        .filter(|l| !l.starts_with('#'))
        .collect();
    for (i, line) in tsv.lines().filter(|l| !l.starts_with('#')).enumerate() {
        let f: Vec<&str> = line.split('\t').collect();
        let text = config(f[0]);
        let url = unhex(f[1]);
        let calls: Vec<String> = f[3]
            .split(',')
            .filter(|c| !c.is_empty())
            .map(|c| c.split('+').map(unhex).collect::<Vec<_>>().join("+"))
            .collect();
        let cfg = parse(text.as_bytes()).unwrap();
        let user = gitconfig::credential::Request::from_url(&url)
            .unwrap()
            .username
            .filter(|u| !u.is_empty());
        let s = gitconfig::credential::git2_settings(&cfg, url.as_bytes(), user.as_deref());
        let input: String = s
            .lines
            .iter()
            .map(|(k, v)| format!("+{k}={}", String::from_utf8_lossy(v)))
            .collect();
        let want: Vec<String> = s
            .helpers
            .iter()
            .map(|e| format!("{}{input}", e.value_str().unwrap()))
            .collect();
        if want != calls {
            wrong.push(format!(
                "{text}{url}\n  git2:  {calls:?}\n  model: {want:?}"
            ));
        }
        // The replayed git cases, then git2.py's extra ones.
        if let Some(g) = git.get(i).and_then(|g| g.split('\t').nth(3)) {
            let password = gitconfig::credential::Request::from_url(&url)
                .unwrap()
                .password
                .is_some();
            if !password && !(g.is_empty() && f[3].is_empty()) {
                some += 1;
                alike += usize::from(g == f[3]);
                none += usize::from(f[3].is_empty());
            }
        }
        checked += 1;
    }
    assert!(
        wrong.is_empty(),
        "{} of {checked} differ, e.g.\n{}",
        wrong.len(),
        wrong[..wrong.len().min(8)].join("\n")
    );
    eprintln!(
        "credential helpers: git2 0.21.0 (cargo): {checked} cases predicted; where git 2.52.0 \
         or git2 runs a helper, git2 runs the same ones with the same input in {alike} of \
         {some}, and none at all in {none}"
    );
}
