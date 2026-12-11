//! `proofkit scan`, end to end: real directories, the built binary, its exit
//! status and every output format.

use proofkit::json::{self, Json};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

/// A directory of its own for one test, below cargo's directory for test files.
struct Tree {
    root: PathBuf,
}

impl Tree {
    fn new(name: &str) -> Tree {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("scan-{name}"));
        // What an earlier run left behind.
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("a directory for the test");
        Tree { root }
    }

    fn file(&self, path: &str, content: impl AsRef<[u8]>) -> &Tree {
        let full = self.root.join(path);
        std::fs::create_dir_all(full.parent().expect("a file has a parent")).expect("the directory of the file");
        std::fs::write(full, content).expect("the file");
        self
    }

    /// A repository: a `.git` with the index that git wrote for
    /// `tests/data/git-index/v2.paths`. Those paths are committed.
    fn repository(&self, below: &str) -> &Tree {
        self.file(&format!("{below}.git/index"), include_bytes!("data/git-index/v2.index"))
    }

    fn run(&self, args: &[&str], stdin: Option<&[u8]>) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_proofkit"));
        command.arg("scan").args(args).current_dir(&self.root).stdout(Stdio::piped()).stderr(Stdio::piped());
        // No git configuration of the machine reaches the walk.
        command.env("GIT_CONFIG_NOSYSTEM", "1").env("GIT_CONFIG_GLOBAL", self.root.join("no-such-config")).env("XDG_CONFIG_HOME", self.root.join("no-such-dir")).env("HOME", self.root.join("no-such-home"));
        command.env_remove("NO_COLOR").stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() });
        let mut child = command.spawn().expect("the binary starts");
        if let Some(data) = stdin {
            child.stdin.take().expect("piped").write_all(data).expect("the binary reads its input");
        }
        child.wait_with_output().expect("the binary exits")
    }

    fn scan(&self, args: &[&str]) -> (i32, String, String) {
        let out = self.run(args, None);
        (out.status.code().expect("an exit status"), text(&out.stdout), text(&out.stderr))
    }

    /// `--json`: the objects, one per line.
    fn objects(&self, args: &[&str]) -> Vec<Json> {
        let (_, out, _) = self.scan(&[&["--json"], args].concat());
        out.lines().map(|line| json::parse(line).unwrap_or_else(|| panic!("not JSON: {line}"))).collect()
    }

    /// The paths `--json` reports, and of those the ones with `"ok": false`.
    fn checked(&self, args: &[&str]) -> (Vec<String>, Vec<String>) {
        let objects = self.objects(args);
        let path = |object: &Json| json::as_str(json::get(object, "path").expect("a path")).expect("text").to_string();
        let failed = objects.iter().filter(|object| json::get(object, "ok").and_then(json::as_bool) == Some(false)).map(path).collect();
        (objects.iter().map(path).collect(), failed)
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("UTF-8 output")
}

/// Wrapped text as one line: where a sentence breaks is not what a test is about.
fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn rules(object: &Json) -> Vec<String> {
    let findings = json::as_array(json::get(object, "findings").expect("findings")).expect("an array");
    findings.iter().map(|f| json::as_str(json::get(f, "rule").expect("a rule")).expect("text").to_string()).collect()
}

const SPLIT_ENV: &str = "PASS=p@ss#word\n";
const BIG_ID: &str = "{\"id\": 9007199254740993}\n";
const SPLIT_CSV: &str = "id,name\r\n1,\"a\r\nb\"\r\n";

#[test]
fn exit_status_follows_the_findings() {
    let tree = Tree::new("exit");
    tree.file("conf/app.toml", "a = 1\n").file("Dockerfile", "FROM alpine\nUSER app\n");
    let (code, out, err) = tree.scan(&[]);
    assert_eq!((code, out.as_str(), err.as_str()), (0, "2 files checked: no findings.\n", ""));

    // A medium finding: fails by default, passes with --fail-on high.
    tree.file("main.tf", "variable \"t\" {\n  default = 1e3\n}\n");
    let (code, out, _) = tree.scan(&[]);
    assert_eq!(code, 1);
    assert!(out.starts_with("main.tf:2  medium  terraform/exponent-number\n    "), "{out}");
    assert!(out.ends_with("\n1 finding in 1 of 3 files checked: 1 medium.\nWhat a rule means: proofkit explain <rule>\n"), "{out}");
    assert_eq!(tree.scan(&["--fail-on", "high"]).0, 0);
    assert_eq!(tree.scan(&["--fail-on=high", "."]).0, 0);

    // A note: hidden and harmless, until asked for.
    let notes = Tree::new("exit-notes");
    notes.file("Dockerfile", "FROM alpine\n");
    let (code, out, _) = notes.scan(&[]);
    assert_eq!((code, out.as_str()), (0, "1 file checked: no findings. 1 note not shown (--notes).\n"));
    let (code, out, _) = notes.scan(&["--notes"]);
    assert_eq!(code, 0);
    assert!(out.starts_with("Dockerfile:1  low  dockerfile/runs-as-root\n") && out.contains("1 finding in 1 of 1 file checked: 1 low."), "{out}");
    assert_eq!(notes.scan(&["--fail-on", "low"]).0, 1);

    // A path that is not there: exit 2, and the rest is still checked.
    let (code, out, err) = tree.scan(&["nowhere", "Dockerfile"]);
    assert_eq!(code, 2);
    assert!(err.starts_with("proofkit: nowhere: "), "{err}");
    assert_eq!(out, "1 file checked: no findings.\n");

    // Nothing that scan reads.
    let empty = Tree::new("exit-empty");
    empty.file("README.md", "# hi\n");
    let (code, out, _) = empty.scan(&[]);
    assert_eq!(code, 0);
    assert!(out.starts_with("No files to check: scan reads Dockerfile, .env,"), "{out}");
    let (code, out, _) = empty.scan(&["README.md"]);
    assert_eq!(code, 0);
    assert!(flat(&out).ends_with("as one of them. 1 file of no known kind skipped (--as KIND)."), "{out}");
}

#[test]
fn a_directory_is_walked_as_git_sees_it() {
    let tree = Tree::new("git");
    tree.repository("");
    tree.file(".gitignore", "*.env\n/secret/\n*.csv\n!shown.csv\n");
    // Committed, though a pattern matches them: part of the repository.
    tree.file("committed.env", SPLIT_ENV).file("my file.csv", SPLIT_CSV).file("secret/kept.json", BIG_ID).file("secret/deep/also.json", BIG_ID);
    // Not committed and ignored: git does not see them.
    tree.file("local.env", SPLIT_ENV).file("other.csv", SPLIT_CSV).file("secret/local.json", BIG_ID).file("secret/deep/local.json", BIG_ID);
    // Not committed and not ignored: about to be.
    tree.file("new.json", BIG_ID).file("shown.csv", SPLIT_CSV).file("conf/app.toml", "a = 1\n");
    // Inside .git nothing is read.
    tree.file(".git/config.json", BIG_ID);

    let (checked, failed) = tree.checked(&[]);
    assert_eq!(checked, ["committed.env", "conf/app.toml", "my file.csv", "new.json", "secret/deep/also.json", "secret/kept.json", "shown.csv"]);
    assert_eq!(failed, ["committed.env", "my file.csv", "new.json", "secret/deep/also.json", "secret/kept.json", "shown.csv"]);

    // --no-ignore reads the rest too; .git stays closed.
    let (checked, _) = tree.checked(&["--no-ignore"]);
    assert_eq!(checked, ["committed.env", "conf/app.toml", "local.env", "my file.csv", "new.json", "other.csv", "secret/deep/also.json", "secret/deep/local.json", "secret/kept.json", "secret/local.json", "shown.csv"]);

    // A file that is named is checked, ignored or not.
    assert_eq!(tree.checked(&["local.env", "secret/local.json"]).1, ["local.env", "secret/local.json"]);
    // A directory that git ignores is, when it is named, read in full.
    assert_eq!(tree.checked(&["secret"]).0, ["secret/deep/also.json", "secret/deep/local.json", "secret/kept.json", "secret/local.json"]);
    // A directory below the top keeps the rules of the top.
    tree.file("conf/local.env", SPLIT_ENV);
    assert_eq!(tree.checked(&["conf"]).0, ["conf/app.toml"]);
    assert_eq!(tree.checked(&["conf/"]).0, ["conf/app.toml"]);

    // A repository inside the tree goes by its own index and its own rules.
    tree.repository("vendor/lib/");
    tree.file("vendor/lib/.gitignore", "*.json\n").file("vendor/lib/secret/kept.json", BIG_ID).file("vendor/lib/extra.json", BIG_ID).file("vendor/lib/committed.env", SPLIT_ENV);
    let (checked, _) = tree.checked(&["vendor"]);
    assert_eq!(checked, ["vendor/lib/committed.env", "vendor/lib/secret/kept.json"]);
}

#[test]
fn an_index_that_cannot_be_read_is_a_warning_not_a_guess() {
    let tree = Tree::new("git-broken");
    tree.file(".git/index", "not an index").file(".gitignore", "*.env\n").file("committed.env", SPLIT_ENV).file("new.json", BIG_ID);
    let (code, out, err) = tree.scan(&[]);
    assert_eq!(code, 1);
    assert_eq!(err, "proofkit: warning: .: the git index was not read (it is not an index file); committed files that a .gitignore pattern matches are not checked\n");
    assert!(out.contains("new.json:1  high  json/unsafe-integer") && !out.contains("committed.env"), "{out}");
    // A split index lists only the last changes: also refused.
    tree.file(".git/index", include_bytes!("data/git-index/split.index"));
    assert!(tree.scan(&[]).2.contains("the git index was not read (it is a split index)"));
    // No index at all: nothing is committed yet.
    std::fs::remove_file(tree.root.join(".git/index")).expect("the index");
    assert_eq!(tree.scan(&[]).2, "");
}

#[cfg(unix)]
#[test]
fn symbolic_links_are_not_followed() {
    let tree = Tree::new("links");
    let outside = Tree::new("links-outside");
    outside.file("real.env", SPLIT_ENV).file("dir/inner.json", BIG_ID);
    tree.file("ok.toml", "a = 1\n");
    std::os::unix::fs::symlink(outside.root.join("real.env"), tree.root.join("linked.env")).expect("a link");
    std::os::unix::fs::symlink(outside.root.join("dir"), tree.root.join("linked-dir")).expect("a link");
    std::os::unix::fs::symlink(&tree.root, tree.root.join("again")).expect("a link");
    assert_eq!(tree.checked(&[]).0, ["ok.toml"]);
    // Named, a link is what the person asked for.
    assert_eq!(tree.checked(&["linked.env"]).1, ["linked.env"]);
}

#[test]
fn exclude_only_and_disable_narrow_the_run() {
    let tree = Tree::new("narrow");
    tree.file(".env", SPLIT_ENV).file("data/a.json", BIG_ID).file("data/b.csv", SPLIT_CSV).file("tests/fixtures/bad.json", BIG_ID).file("tests/ok.json", "{}\n");

    assert_eq!(tree.checked(&[]).0, [".env", "data/a.json", "data/b.csv", "tests/fixtures/bad.json", "tests/ok.json"]);
    assert_eq!(tree.checked(&["--exclude", "tests/fixtures/"]).0, [".env", "data/a.json", "data/b.csv", "tests/ok.json"]);
    assert_eq!(tree.checked(&["--exclude=*.json", "--exclude", "!ok.json", "--exclude", "/.env"]).0, ["data/b.csv", "tests/ok.json"]);
    // Anchored at the directory that is named, and not applied to a named file.
    assert_eq!(tree.checked(&["--exclude", "/a.json", "data"]).0, ["data/b.csv"]);
    assert_eq!(tree.checked(&["--exclude", "*.json", "data/a.json"]).0, ["data/a.json"]);

    assert_eq!(tree.checked(&["--only", "json"]).0, ["data/a.json", "tests/fixtures/bad.json", "tests/ok.json"]);
    assert_eq!(tree.checked(&["--only", "env,csv"]).0, [".env", "data/b.csv"]);
    assert_eq!(tree.checked(&["--only", "env", "--only=csv"]).0, [".env", "data/b.csv"]);

    // A rule that is switched off: the file is still checked, and passes.
    assert_eq!(tree.checked(&["--disable", "json/unsafe-integer"]).1, [".env", "data/b.csv"]);
    assert_eq!(tree.checked(&["--disable", "json/*,csv/bare-carriage-return", "--disable=env/unquoted-hash"]).1, [""; 0]);
    let (code, out, _) = tree.scan(&["--disable", "json/*", "--only", "json"]);
    assert_eq!((code, out.as_str()), (0, "3 files checked: no findings. 2 findings of disabled rules left out.\n"));

    for (args, message) in [
        (&["--disable", "json/unsafe-intege"][..], "--disable: 'json/unsafe-intege' is not a rule of scan"),
        (&["--disable", "url/host-mismatch"], "--disable: 'url/host-mismatch' is not a rule of scan"),
        (&["--disable", "*"], "--disable: '*' is not a rule of scan"),
        (&["--only", "yaml"], "--only: unknown file kind 'yaml'"),
        (&["--as", "yaml", ".env"], "--as: unknown file kind 'yaml'"),
        (&["--format", "xml"], "--format: unknown format 'xml'"),
        (&["--json", "--format", "sarif"], "--json and --format sarif cannot be combined"),
        (&["--exclude"], "--exclude needs a pattern, as in .gitignore"),
        (&["-"], "scan: '-' reads standard input and needs --as KIND"),
        (&["--frob"], "unknown option '--frob'"),
    ] {
        let (code, out, err) = tree.scan(args);
        assert_eq!((code, out.as_str()), (2, ""), "{args:?}");
        assert!(err.starts_with(&format!("proofkit: {message}")) && err.ends_with("Try 'proofkit --help'.\n"), "{args:?}: {err}");
    }
}

#[test]
fn a_named_file_can_be_read_as_any_kind() {
    let tree = Tree::new("as");
    tree.file("settings.conf", SPLIT_ENV).file("build.txt", "FROM alpine\nRUN <<EOF\nUSER app\nEOF\n");
    assert_eq!(tree.scan(&["settings.conf"]).0, 0);
    let (code, out, _) = tree.scan(&["--as", "env", "settings.conf"]);
    assert_eq!(code, 1);
    assert!(out.starts_with("settings.conf:1  high  env/unquoted-hash\n"), "{out}");
    // --as is for what is named: a directory keeps going by file names.
    assert_eq!(flat(&tree.scan(&["--as", "env", "."]).1), "No files to check: scan reads Dockerfile, .env, *.tf, *.toml, *.json, *.csv and git config files, and --as KIND reads a named file as one of them.");

    // Standard input.
    let out = tree.run(&["--as", "dockerfile", "-"], Some(b"FROM alpine\nRUN <<EOF\nUSER app\nEOF\n"));
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stdout).contains("<stdin>:3  high  dockerfile/heredoc-phantom-instruction\n"), "{}", text(&out.stdout));
    let out = tree.run(&["--as", "json", "--json", "-"], Some(b"{\"a\": 1}"));
    assert_eq!((out.status.code(), text(&out.stdout).as_str()), (Some(0), "{\"path\":\"<stdin>\",\"kind\":\"json\",\"ok\":true,\"findings\":[]}\n"));
}

#[test]
fn values_stay_out_of_the_report() {
    let tree = Tree::new("values");
    tree.file(".env", "DB_PASS=hunter2#prod\n").file("people.csv", "id,name\r\n1,\"Ada\r\nLovelace\"\r\n").file("ids.json", "{\"account\": 90071992547409931234}\n");
    tree.file(".gitmodules", "[submodule \"lib\"]\n\tpath = lib\n\turl = https://bot:s3cr3t-token@example.com/lib.git\n");
    for format in ["text", "json", "github", "sarif"] {
        let (code, out, _) = tree.scan(&["--notes", "--format", format]);
        assert_eq!(code, 1, "{format}");
        for secret in ["hunter2", "prod", "Ada", "Lovelace", "90071992547409931234", "s3cr3t-token"] {
            assert!(!out.contains(secret), "{format}: {secret} in {out}");
        }
        assert!(out.contains("DB_PASS") && out.contains("gitconfig/plaintext-password"), "{format}: {out}");
    }
    // On request: the values, but never the password of a URL.
    let (_, out, _) = tree.scan(&["--show-values"]);
    assert!(out.contains("\"hunter2#prod\"") && out.contains("\"hunter2\"") && out.contains("Ada") && out.contains("90071992547409931234"), "{out}");
    assert!(!out.contains("s3cr3t-token"), "{out}");
}

#[test]
fn every_format_carries_the_same_findings() {
    let tree = Tree::new("formats");
    tree.file(".env", SPLIT_ENV).file("a b/ids.json", BIG_ID).file("ok.toml", "a = 1\n").file("Dockerfile", "FROM alpine\n");

    let objects = tree.objects(&[]);
    assert_eq!(objects.len(), 4);
    for object in &objects {
        let Json::Object(pairs) = object else { panic!("an object") };
        assert_eq!(pairs.iter().map(|(key, _)| key.as_str()).collect::<Vec<_>>(), ["path", "kind", "ok", "findings"]);
    }
    assert_eq!(objects.iter().map(rules).collect::<Vec<_>>(), [vec!["env/unquoted-hash"], vec!["dockerfile/runs-as-root"], vec!["json/unsafe-integer"], vec![]]);
    // Notes are in the JSON whatever --notes says; they do not fail a file.
    assert_eq!(json::get(&objects[1], "ok").and_then(json::as_bool), Some(true));

    let (code, out, _) = tree.scan(&["--format", "github"]);
    assert_eq!(code, 1);
    let lines: Vec<&str> = out.lines().collect();
    assert!(lines[0].starts_with("::error file=.env,line=1,title=env/unquoted-hash::PASS%3A python") || lines[0].starts_with("::error file=.env,line=1,title=env/unquoted-hash::PASS: python"), "{out}");
    assert!(lines[1].starts_with("::error file=a b/ids.json,line=1,title=json/unsafe-integer::"), "{out}");
    assert_eq!(lines[2..], ["", "2 findings in 2 of 4 files checked: 2 high. 1 note not shown (--notes).", "What a rule means: proofkit explain <rule>"]);
    assert!(tree.scan(&["--format", "github", "--notes"]).1.contains("::notice file=Dockerfile,line=1,title=dockerfile/runs-as-root::"));

    let (code, out, _) = tree.scan(&["--format", "sarif"]);
    assert_eq!((code, out.lines().count()), (1, 1));
    let log = json::parse(out.trim_end()).expect("SARIF is JSON");
    assert_eq!(json::get(&log, "version").and_then(json::as_str), Some("2.1.0"));
    let run = &json::as_array(json::get(&log, "runs").unwrap()).unwrap()[0];
    let results = json::as_array(json::get(run, "results").unwrap()).unwrap();
    assert_eq!(results.iter().map(|r| json::as_str(json::get(r, "ruleId").unwrap()).unwrap()).collect::<Vec<_>>(), ["env/unquoted-hash", "json/unsafe-integer"]);
    assert!(out.contains("\"uri\":\"a%20b/ids.json\"") && out.contains("\"executionSuccessful\":true"), "{out}");
    let (_, out, _) = tree.scan(&["--format", "sarif", "--notes"]);
    assert!(out.contains("\"ruleId\":\"dockerfile/runs-as-root\",\"ruleIndex\":1,\"level\":\"note\""), "{out}");

    // A path that cannot be read is in every format.
    let (code, out, err) = tree.scan(&["--json", "gone.env"]);
    assert_eq!((code, err.as_str()), (2, ""));
    let object = json::parse(out.trim_end()).unwrap();
    assert_eq!((json::get(&object, "path").and_then(json::as_str), json::get(&object, "ok").and_then(json::as_bool)), (Some("gone.env"), Some(false)));
    assert!(json::get(&object, "error").is_some());
    let (code, out, _) = tree.scan(&["--format", "sarif", "gone.env"]);
    assert_eq!(code, 2);
    assert!(out.contains("\"executionSuccessful\":false") && out.contains("\"level\":\"error\",\"message\":{\"text\":\"not read: "), "{out}");
}

#[test]
fn a_file_too_large_to_read_is_said_so() {
    let tree = Tree::new("large");
    let megabytes = 4 << 20;
    // Data can be this large: left alone, and mentioned.
    tree.file("big.json", format!("[{}1]", "1,".repeat(megabytes / 2)));
    tree.file("cells.csv", "a\n".repeat(250_001));
    tree.file("ok.csv", "a,b\n".repeat(1000));
    let (code, out, _) = tree.scan(&[]);
    assert_eq!(code, 0);
    assert_eq!(flat(&out), "1 file checked: no findings. 2 files not read (big.json: over 4 MiB; cells.csv: more than 250,000 cells); name a file to check it anyway.");
    let objects = tree.objects(&[]);
    assert_eq!(json::to_string(&objects[0]), "{\"path\":\"big.json\",\"kind\":\"json\",\"skipped\":\"over 4 MiB\"}");
    assert_eq!(json::to_string(&objects[1]), "{\"path\":\"cells.csv\",\"kind\":\"csv\",\"skipped\":\"more than 250,000 cells\"}");
    assert!(tree.scan(&["--format", "github"]).1.starts_with("::notice file=big.json,title=not checked::over 4 MiB; name the file to check it anyway\n"));
    let (_, sarif, _) = tree.scan(&["--format", "sarif"]);
    assert!(sarif.contains("\"toolExecutionNotifications\":[{\"level\":\"note\",\"message\":{\"text\":\"not checked: over 4 MiB\"}"), "{sarif}");
    // Named, they are read.
    let (code, out, _) = tree.scan(&["big.json", "cells.csv"]);
    assert_eq!((code, out.as_str()), (0, "2 files checked: no findings.\n"));

    // No real .env file is this large: a finding, so that padding is no way past the check.
    tree.file("padded.env", format!("{}{}", SPLIT_ENV, "B=1\n".repeat(megabytes / 4)));
    let (code, out, _) = tree.scan(&["--only", "env"]);
    assert_eq!(code, 1);
    assert!(out.starts_with("padded.env  medium  env/not-checked\n    not checked: larger than 4 MiB; name the file to check it\n"), "{out}");
    assert!(tree.scan(&["padded.env"]).1.starts_with("padded.env:1  high  env/unquoted-hash\n"));
}

#[test]
fn files_built_to_break_a_parser_end_in_a_report() {
    let tree = Tree::new("hostile");
    tree.file("deep.toml", format!("{} = 1\n", vec!["a"; 100_000].join(".")));
    tree.file("nested.env", format!("K={}x{}\n", "${A:-".repeat(200_000), "}".repeat(200_000)));
    tree.file("urls.gitconfig", format!("[url \"https://e.example/\"]\n{}", (0..120_000).map(|i| format!("\tinsteadOf = x{i}\n")).collect::<String>()));
    tree.file("deep.json", format!("{}{}", "[".repeat(1_000_000), "]".repeat(1_000_000)));
    tree.file("deep.tf", format!("x = {}1{}\n", "[".repeat(200_000), "]".repeat(200_000)));
    tree.file("latin1.env", b"A=1\n# caf\xe9\nPASS=p@ss#word\n");
    tree.file("many.env", "A=$\n".repeat(300_000));
    tree.file("Dockerfile", format!("FROM alpine\n{}", "RUN <<EOF\nUSER app\nEOF\n".repeat(50_000)));
    let started = std::time::Instant::now();
    let objects = tree.objects(&[]);
    // Without the limits these take minutes, all of the memory, or the process.
    assert!(started.elapsed().as_secs() < 60, "{:?}", started.elapsed());
    let found: Vec<(String, Vec<String>)> = objects.iter().map(|object| (json::as_str(json::get(object, "path").unwrap()).unwrap().to_string(), rules(object))).collect();
    for (path, rule) in [("deep.json", "json/deep-nesting"), ("deep.tf", "terraform/not-checked"), ("deep.toml", "toml/not-checked"), ("latin1.env", "env/not-checked"), ("nested.env", "env/not-checked"), ("urls.gitconfig", "gitconfig/not-checked")] {
        assert!(found.contains(&(path.to_string(), vec![rule.to_string()])), "{path}: {found:?}");
    }
    assert_eq!(objects.iter().filter(|object| json::get(object, "ok").and_then(json::as_bool) == Some(false)).count(), 8);
    // One rule 300,000 times over (the key the loaders split on, and a note
    // for every other line): a hundred notes are listed, the rest counted.
    let many = objects.iter().find(|object| json::get(object, "path").and_then(json::as_str) == Some("many.env")).expect("many.env");
    assert_eq!(rules(many).len(), 101);
    assert!(json::to_string(many).ends_with(",\"omitted\":[{\"rule\":\"env/dollar\",\"severity\":\"low\",\"count\":299899}]}"));
    let (_, out, _) = tree.scan(&["many.env"]);
    assert!(out.ends_with("\n1 finding in 1 of 1 file checked: 1 high. 299,999 notes not shown (--notes).\nWhat a rule means: proofkit explain <rule>\n"), "{out}");
    let (_, out, _) = tree.scan(&["--notes", "many.env"]);
    assert!(out.len() < 2000 && out.contains("many.env  299,997 more of env/dollar (lines 4, 5, 6, 7, 8, 9, 10, 11, ...)\n"), "{out}");
}

#[test]
fn scan_options_belong_to_scan() {
    for option in [&["--notes"][..], &["--no-ignore"], &["--show-values"], &["--as", "env"], &["--only", "env"], &["--format", "json"], &["--exclude", "x"], &["--disable", "csv/*"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_proofkit")).args(["check", "hex", "aa"]).args(option).output().expect("the binary runs");
        assert_eq!(out.status.code(), Some(2), "{option:?}");
        assert_eq!(text(&out.stderr), format!("proofkit: {} is an option of 'proofkit scan'\nTry 'proofkit --help'.\n", option[0]));
    }
    let out = Command::new(env!("CARGO_BIN_EXE_proofkit")).args(["scan", "--help"]).output().expect("the binary runs");
    assert_eq!(out.status.code(), Some(0));
    let help = text(&out.stdout);
    for kind in proofkit::scan::FILE_KINDS {
        assert!(help.contains(&format!("\n  {}\n", kind.name)) && help.contains(kind.readers.split(',').next().unwrap().split_whitespace().next().unwrap()), "{}", kind.name);
    }
    for option in ["--as", "--only", "--exclude", "--disable", "--no-ignore", "--notes", "--show-values", "--fail-on", "--format", "--json"] {
        assert!(help.contains(&format!("\n  {option}")), "{option}");
    }
}
