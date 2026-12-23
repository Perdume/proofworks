//! gitconfig_explain, against the git on PATH:
//! - oracle (values and origins): random homes and repositories (global and
//!   XDG config, the repository's config, include.path and includeIf with
//!   gitdir:, gitdir/i:, onbranch:, hasconfig:remote.*.url: and unknown
//!   conditions, missing and relative includes): for every key git lists,
//!   the tool's values, files, scopes and order equal
//!   `git config --list --show-origin --show-scope -z`, the value equals
//!   `git config --get`, and each include is read exactly when git lists the
//!   marker key of its file.
//! - oracle (URLs): random insteadOf / pushInsteadOf rules and remotes: the
//!   tool's URLs equal `git ls-remote --get-url` and
//!   `git remote get-url [--push] --all`.
//! - oracle (credentials): random credential sections: the helpers, in
//!   order, equal the commands `git credential fill` runs (GIT_TRACE).
//! - oracle (aliases): random alias values: the tool's verdict, message and
//!   exit status equal running `git <alias>`.
//! - oracle (identity): random user.*, author.* and committer.* settings:
//!   the author and committer equal `git var GIT_AUTHOR_IDENT` and
//!   `GIT_COMMITTER_IDENT`, and where git dies, its message.
//! - documented: the traps in the tool description and README.
//!
//! git runs with an empty environment except HOME, PATH and
//! GIT_CONFIG_NOSYSTEM=1, and the tool gets the same variables.

mod common;

use common::*;
use devfacts::tools::gitconfig::{explain_with, mask_userinfo};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Call the tool with these environment variables, checking the arguments
/// against the input schema and the result against the output schema.
fn explain(args: Json, vars: &[(&str, String)]) -> (String, Json) {
    let server = devfacts::server();
    let tool = server.tools().iter().find(|t| t.name == "gitconfig_explain").unwrap();
    if let Err(e) = mcpserve::schema::validate(&tool.input_schema, &args) {
        panic!("arguments do not match the input schema: {e}");
    }
    let map: BTreeMap<String, Vec<u8>> = vars.iter().map(|(k, v)| (k.to_string(), v.as_bytes().to_vec())).collect();
    let r = explain_with(&args, &|k| map.get(k).cloned());
    assert!(!r.is_error, "gitconfig_explain failed: {}", r.summary);
    let value = r.structured.unwrap();
    if let Err(e) = mcpserve::schema::validate(tool.output_schema.as_ref().unwrap(), &value) {
        panic!("result does not match the output schema: {e}\n{}", mcpserve::json::to_string(&value));
    }
    (r.summary, value)
}

/// A home directory and a repository in it.
struct Scene {
    home: PathBuf,
    root: PathBuf,
}

impl Scene {
    fn new(tag: &str) -> Scene {
        let base = tmpdir(tag);
        let home = base.join("home");
        std::fs::create_dir_all(&home).unwrap();
        Scene { root: home.join("work/proj"), home }
    }

    fn vars(&self) -> Vec<(&'static str, String)> {
        vec![("HOME", self.home.display().to_string()), ("GIT_CONFIG_NOSYSTEM", "1".into())]
    }

    fn args(&self, extra: Vec<(&str, Json)>) -> Json {
        let mut pairs = vec![("root", s(self.root.display().to_string()))];
        pairs.extend(extra);
        obj(pairs)
    }

    /// git in `dir` with only HOME, PATH and GIT_CONFIG_NOSYSTEM set.
    fn git(&self, dir: &Path, args: &[&str], stdin: Option<&[u8]>, extra: &[(&str, &str)]) -> (i32, Vec<u8>, Vec<u8>) {
        use std::io::Write;
        let mut cmd = Command::new("git");
        cmd.args(args)
            .current_dir(dir)
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C")
            .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (k, v) in extra {
            cmd.env(k, v);
        }
        let mut child = cmd.spawn().expect("git must be installed for the oracle tests");
        if let Some(input) = stdin {
            child.stdin.take().unwrap().write_all(input).unwrap();
        }
        let out = child.wait_with_output().unwrap();
        (out.status.code().unwrap_or(-1), out.stdout, out.stderr)
    }

    fn init(&self, branch: &str) {
        std::fs::create_dir_all(&self.root).unwrap();
        let (code, _, err) = self.git(&self.root, &["init", "-q"], None, &[]);
        assert_eq!(code, 0, "{}", String::from_utf8_lossy(&err));
        let (code, _, _) = self.git(&self.root, &["symbolic-ref", "HEAD", &format!("refs/heads/{branch}")], None, &[]);
        assert_eq!(code, 0);
    }

    /// How the tool names a path git printed.
    fn shown(&self, git_path: &str) -> String {
        let p = Path::new(git_path);
        if !p.is_absolute() {
            return git_path.to_string();
        }
        if let Ok(rel) = p.strip_prefix(&self.root) {
            return rel.display().to_string();
        }
        let home = self.home.display().to_string();
        match git_path.strip_prefix(&home) {
            Some(rest) if rest.starts_with('/') => format!("~{rest}"),
            _ => git_path.to_string(),
        }
    }
}

fn text(v: &Json) -> Option<String> {
    match v {
        Json::String(t) => Some(t.clone()),
        _ => None,
    }
}

fn location(v: &Json) -> (String, usize) {
    (str_of(v, "file").to_string(), num_of(v, "line"))
}

/// One line of `git config --list --show-origin --show-scope -z`.
#[derive(Debug, PartialEq)]
struct Listed {
    scope: String,
    file: String,
    key: String,
    value: Option<String>,
}

fn parse_list(out: &[u8]) -> Vec<Listed> {
    let fields: Vec<&[u8]> = out.split(|&c| c == 0).collect();
    let mut items = Vec::new();
    let mut i = 0;
    while i + 2 < fields.len() {
        let scope = String::from_utf8_lossy(fields[i]).into_owned();
        let file = String::from_utf8_lossy(fields[i + 1].strip_prefix(b"file:").unwrap_or(fields[i + 1])).into_owned();
        let kv = fields[i + 2];
        let (key, value) = match kv.iter().position(|&c| c == b'\n') {
            Some(nl) => (String::from_utf8_lossy(&kv[..nl]).into_owned(), Some(String::from_utf8_lossy(&kv[nl + 1..]).into_owned())),
            None => (String::from_utf8_lossy(kv).into_owned(), None),
        };
        items.push(Listed { scope, file, key, value });
        i += 3;
    }
    items
}

// ---------------------------------------------------------------------------
// values, origins and includes
// ---------------------------------------------------------------------------

const KEYS: &[&str] = &["user.name", "user.email", "core.autocrlf", "pull.rebase", "init.defaultbranch", "s.a", "s.b", "t.x"];
const VALUES: &[&str] = &["one", "two", "\"quoted value\"", "", "true", "a b"];

/// A random config file: settings, includes and markers.
fn random_file(r: &mut Rng, marker: usize, includes: &mut Vec<(String, String)>, conds: &[&str]) -> String {
    let mut t = format!("[m]\n\tf{marker} = here\n");
    for _ in 0..r.below(4) {
        let key = r.pick(KEYS);
        let (sec, name) = key.split_once('.').unwrap();
        if r.chance(10) {
            t.push_str(&format!("[{sec}]\n\t{name}\n"));
        } else {
            t.push_str(&format!("[{sec}]\n\t{name} = {}\n", r.pick(VALUES)));
        }
        if r.chance(55) {
            let target = format!("inc{}-{}", marker, includes.len());
            let how = r.below(3);
            let path = match how {
                0 => target.clone(),
                1 => format!("~/{target}"),
                _ => format!("sub/{target}"),
            };
            let cond = if r.chance(70) { Some(*r.pick(conds)) } else { None };
            match cond {
                Some(c) => t.push_str(&format!("[includeIf \"{c}\"]\n\tpath = {path}\n")),
                None => t.push_str(&format!("[include]\n\tpath = {path}\n")),
            }
            includes.push((target, path));
        }
    }
    t
}

#[test]
fn values_origins_and_includes_against_git() {
    let seeds: u64 = std::env::var("DEVFACTS_GITCONFIG_SCENES").ok().and_then(|v| v.parse().ok()).unwrap_or(120);
    let conds = [
        "gitdir:~/work/",
        "gitdir:~/work",
        "gitdir:~/work/proj",
        "gitdir:~/work/proj/.git",
        "gitdir:~/WORK/",
        "gitdir/i:~/WORK/",
        "gitdir:proj/",
        "gitdir:**/proj/**",
        "gitdir:~/oss/",
        "gitdir:./",
        "onbranch:main",
        "onbranch:feat/",
        "onbranch:refs/heads/main",
        "hasconfig:remote.*.url:https://github.com/corp/**",
        "hasconfig:remote.*.url:https://example.com/**",
        "GitDir:~/work/",
        "gitdir :~/work/",
    ];
    let (mut keys_checked, mut values_checked, mut includes_checked, mut held, mut not_held) = (0, 0, 0, 0, 0);
    for seed in 0..seeds {
        let mut r = Rng::new(0x6763_0001 + seed);
        let sc = Scene::new("gcx");
        sc.init(*r.pick(&["main", "feat/x", "dev"]));
        let mut includes = Vec::new();
        let mut marker = 0;
        let global = random_file(&mut r, marker, &mut includes, &conds);
        write(&sc.home, ".gitconfig", global.as_bytes());
        marker += 1;
        if r.chance(30) {
            let xdg = random_file(&mut r, marker, &mut includes, &conds);
            write(&sc.home, ".config/git/config", xdg.as_bytes());
            marker += 1;
        }
        let mut local = String::new();
        if r.chance(50) {
            local.push_str("[remote \"origin\"]\n\turl = https://github.com/corp/app.git\n");
        }
        local.push_str(&random_file(&mut r, marker, &mut includes, &conds));
        marker += 1;
        let cfg_path = sc.root.join(".git/config");
        let mut existing = std::fs::read_to_string(&cfg_path).unwrap();
        existing.push_str(&local);
        std::fs::write(&cfg_path, existing).unwrap();
        // Create most included files (in every place a relative path could
        // resolve to), some with includes of their own.
        let mut k = 0;
        while k < includes.len() {
            let (target, _) = includes[k].clone();
            if r.chance(80) {
                let body = random_file(&mut r, marker, &mut includes, &conds);
                for dir in [sc.home.clone(), sc.home.join("sub"), sc.root.join(".git"), sc.root.join(".git/sub"), sc.home.join(".config/git"), sc.home.join(".config/git/sub")] {
                    write(&dir, &target, body.as_bytes());
                }
                marker += 1;
            }
            k += 1;
        }

        let (code, out, err) = sc.git(&sc.root, &["config", "--list", "--show-origin", "--show-scope", "-z"], None, &[]);
        let (_, tool) = explain(sc.args(vec![]), &sc.vars());
        let git_error = code != 0;
        assert_eq!(get(&tool, "error") != Some(&Json::Null), git_error, "seed {seed}: git exit {code} {}", String::from_utf8_lossy(&err));
        let listed = parse_list(&out);
        let mut keys: Vec<String> = listed.iter().map(|l| l.key.clone()).collect();
        keys.sort();
        keys.dedup();
        for chunk in keys.chunks(50) {
            let (_, res) = explain(sc.args(vec![("keys", arr(chunk.iter().map(|k| s(k.clone())).collect()))]), &sc.vars());
            for item in arr_of(&res, "keys") {
                let key = str_of(item, "key").to_string();
                let want: Vec<(Option<String>, String, String)> = listed
                    .iter()
                    .filter(|l| l.key == key)
                    .map(|l| (l.value.clone(), sc.shown(&l.file), l.scope.clone()))
                    .collect();
                let got: Vec<(Option<String>, String, String)> = arr_of(item, "values")
                    .iter()
                    .map(|v| (get(v, "value").and_then(text), location(get(v, "location").unwrap()).0, str_of(v, "scope").to_string()))
                    .collect();
                assert_eq!(got, want, "seed {seed} key {key}\n{}", mcpserve::json::to_string(&res));
                values_checked += want.len();
                keys_checked += 1;
                if !git_error {
                    let (gc, gout, _) = sc.git(&sc.root, &["config", "--get", &key], None, &[]);
                    assert_eq!(gc, 0, "seed {seed}: git config --get {key}");
                    let gv = String::from_utf8_lossy(&gout).trim_end_matches('\n').to_string();
                    let tv = get(item, "value").and_then(text).unwrap_or_default();
                    assert_eq!(tv, gv, "seed {seed}: git config --get {key}");
                }
            }
        }
        // Each include is read exactly when git lists the marker of the
        // file it names (or of the file's copy where it resolves).
        if !git_error {
            for inc in arr_of(&tool, "includes") {
                let outcome = str_of(inc, "outcome");
                let Some(target) = get(inc, "target").and_then(text) else {
                    assert_ne!(outcome, "read");
                    not_held += 1;
                    includes_checked += 1;
                    continue;
                };
                let full = if target.starts_with("~/") {
                    sc.home.join(&target[2..])
                } else if Path::new(&target).is_absolute() {
                    PathBuf::from(&target)
                } else {
                    sc.root.join(&target)
                };
                let body = std::fs::read_to_string(&full).unwrap_or_default();
                let mark = body.lines().nth(1).map(|l| l.trim().split(" = ").next().unwrap_or("").to_string());
                let listed_mark = mark.as_ref().is_some_and(|m| listed.iter().any(|l| l.key == format!("m.{m}") && sc.shown(&l.file) == target));
                assert_eq!(outcome == "read", listed_mark, "seed {seed}: include {}", mcpserve::json::to_string(inc));
                if outcome == "read" {
                    held += 1;
                }
                includes_checked += 1;
            }
        }
        let _ = std::fs::remove_dir_all(sc.home.parent().unwrap());
    }
    println!(
        "oracle: gitconfig_explain on {seeds} homes: {keys_checked} keys, {values_checked} values with file, line order and scope equal git config --list --show-origin --show-scope; {includes_checked} includes ({held} read, {not_held} not) agree with git"
    );
}

// ---------------------------------------------------------------------------
// URLs
// ---------------------------------------------------------------------------

#[test]
fn urls_against_git() {
    let bases = ["git@github.com:", "https://github.com/", "ssh://git@git.corp.example/", "https://mirror.example/", ""];
    let prefixes = ["https://github.com/", "https://github.com/corp/", "git@github.com:", "gh:", "https://", "https://github.com/corp/app"];
    let urls = ["https://github.com/corp/app.git", "https://github.com/other/x", "git@github.com:corp/app.git", "gh:corp/app", "https://gitlab.com/a/b"];
    let mut checked = 0;
    for seed in 0..60u64 {
        let mut r = Rng::new(0x7572_6c00 + seed);
        let sc = Scene::new("gcu");
        sc.init("main");
        let mut global = String::new();
        for _ in 0..1 + r.below(4) {
            let base = r.pick(&bases[..4]);
            let setting = if r.chance(35) { "pushInsteadOf" } else { "insteadOf" };
            global.push_str(&format!("[url \"{base}\"]\n\t{setting} = {}\n", r.pick(&prefixes)));
        }
        write(&sc.home, ".gitconfig", global.as_bytes());
        let mut local = String::from("[remote \"origin\"]\n");
        for _ in 0..1 + r.below(2) {
            local.push_str(&format!("\turl = {}\n", r.pick(&urls)));
        }
        if r.chance(30) {
            local.push_str(&format!("\tpushurl = {}\n", r.pick(&urls)));
        }
        let cfg_path = sc.root.join(".git/config");
        let mut existing = std::fs::read_to_string(&cfg_path).unwrap();
        existing.push_str(&local);
        std::fs::write(&cfg_path, existing).unwrap();

        for url in urls {
            let (code, out, _) = sc.git(&sc.root, &["ls-remote", "--get-url", url], None, &[]);
            assert_eq!(code, 0);
            let (_, res) = explain(sc.args(vec![("url", s(url))]), &sc.vars());
            let u = get(&res, "url").unwrap();
            assert_eq!(str_of(u, "fetch_url"), String::from_utf8_lossy(&out).trim_end(), "seed {seed} url {url}\n{global}");
            checked += 1;
        }
        let (_, res) = explain(sc.args(vec![("remote", s("origin"))]), &sc.vars());
        let rm = get(&res, "remote").unwrap();
        for (flag, field) in [(None, "fetch_urls"), (Some("--push"), "push_urls")] {
            let mut args = vec!["remote", "get-url"];
            args.extend(flag);
            args.extend(["--all", "origin"]);
            let (_, out, _) = sc.git(&sc.root, &args, None, &[]);
            let want: Vec<String> = String::from_utf8_lossy(&out).lines().map(str::to_string).collect();
            let got: Vec<String> = arr_of(rm, field).iter().map(|x| str_of(x, "url").to_string()).collect();
            assert_eq!(got, want, "seed {seed} {field}\n{global}{local}");
            checked += 1;
        }
        let _ = std::fs::remove_dir_all(sc.home.parent().unwrap());
    }
    println!("oracle: gitconfig_explain URLs equal git ls-remote --get-url and git remote get-url [--push] --all in {checked} cases");
}

// ---------------------------------------------------------------------------
// credentials
// ---------------------------------------------------------------------------

/// The helper commands `git credential fill` runs, from its trace.
fn helpers_run(stderr: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(stderr)
        .lines()
        .filter_map(|l| l.split("trace: run_command: ").nth(1))
        .map(|c| c.trim().trim_matches('\'').to_string())
        .filter(|c| c.starts_with("true h"))
        .collect()
}

#[test]
fn credential_helpers_against_git() {
    let sections = [
        "credential",
        "credential \"https://github.com\"",
        "credential \"https://github.com/corp\"",
        "credential \"https://github.com/corp/app.git\"",
        "credential \"github.com\"",
        "credential \"https://*.example.com\"",
        "credential \"https://git.example.com:8443\"",
        "credential \"http://github.com\"",
        "credential \"https://ann@github.com\"",
    ];
    let urls = ["https://github.com/corp/app.git", "https://ann@github.com/corp/app.git", "https://git.example.com:8443/x", "https://git.example.com/x", "http://github.com/x"];
    let mut checked = 0;
    for seed in 0..60u64 {
        let mut r = Rng::new(0x6372_6400 + seed);
        let sc = Scene::new("gcc");
        sc.init("main");
        let mut global = String::new();
        for h in 0..1 + r.below(5) {
            let sec = r.pick(&sections);
            if r.chance(15) {
                global.push_str(&format!("[{sec}]\n\thelper =\n"));
            } else {
                global.push_str(&format!("[{sec}]\n\thelper = !true h{h}\n"));
            }
            if r.chance(15) {
                global.push_str(&format!("[{sec}]\n\tuseHttpPath = true\n"));
            }
        }
        write(&sc.home, ".gitconfig", global.as_bytes());
        for url in urls {
            let input = format!("url={url}\n\n");
            let (_, _, err) = sc.git(&sc.root, &["credential", "fill"], Some(input.as_bytes()), &[("GIT_TRACE", "2")]);
            let want = helpers_run(&err);
            let (_, res) = explain(sc.args(vec![("url", s(url))]), &sc.vars());
            let u = get(&res, "url").unwrap();
            let got: Vec<String> = match get(u, "credential") {
                Some(c @ Json::Object(_)) => arr_of(c, "helpers").iter().map(|h| str_of(h, "command").to_string()).collect(),
                _ => Vec::new(),
            };
            assert_eq!(got, want, "seed {seed} url {url}\n{global}");
            checked += 1;
        }
        let _ = std::fs::remove_dir_all(sc.home.parent().unwrap());
    }
    println!("oracle: gitconfig_explain credential helpers equal the commands git credential fill runs, in order, in {checked} cases");
}

// ---------------------------------------------------------------------------
// aliases
// ---------------------------------------------------------------------------

#[test]
fn aliases_against_git() {
    let values = [
        "status --short",
        "--no-pager status",
        "-p status",
        "-c core.pager=cat status",
        "!true",
        "!",
        "",
        "\"unclosed",
        "--exec-path",
        "--bogus status",
        "-C .. status",
        "--help",
        "\" status\"",
        "st",
        "a1",
        "a2",
        "-c",
        "--git-dir=.git status",
        "version",
    ];
    let mut checked = 0;
    for seed in 0..50u64 {
        let mut r = Rng::new(0x616c_6900 + seed);
        let sc = Scene::new("gca");
        sc.init("main");
        let mut global = String::from("[alias]\n\tst = status --short\n");
        for name in ["a1", "a2", "a3"] {
            // The value exactly as listed: quoted for the config file.
            let v = r.pick(&values).replace('\\', "\\\\").replace('"', "\\\"");
            global.push_str(&format!("\t{name} = \"{v}\"\n"));
        }
        write(&sc.home, ".gitconfig", global.as_bytes());
        let (_, res) = explain(sc.args(vec![("aliases", strings(&["a1", "a2", "a3"]))]), &sc.vars());
        for a in arr_of(&res, "aliases") {
            let name = str_of(a, "name");
            let (code, _, err) = sc.git(&sc.root, &[name], None, &[]);
            let first = String::from_utf8_lossy(&err).lines().next().unwrap_or("").to_string();
            match get(a, "failure") {
                Some(f @ Json::Object(_)) => {
                    assert_eq!(num_of(f, "exit_code") as i32, code, "seed {seed} alias {name}: {}\n{global}", mcpserve::json::to_string(a));
                    let msg = str_of(f, "message");
                    if !msg.is_empty() {
                        // The first line, except for a bare `!`, where git
                        // 2.43 first says it cannot run the empty command.
                        let said = String::from_utf8_lossy(&err);
                        assert!(first == msg || said.lines().any(|l| l.starts_with(msg)), "seed {seed} alias {name}: git says {said:?}, tool {msg:?}\n{global}");
                    }
                    assert!(!bool_of(a, "runs"));
                }
                _ => {
                    assert!(bool_of(a, "runs"), "seed {seed} alias {name}");
                    assert!(
                        !first.starts_with("fatal: alias") && !first.starts_with("fatal: bad alias") && !first.starts_with("fatal: empty alias") && !first.starts_with("fatal: recursive"),
                        "seed {seed} alias {name}: git says {first:?}\n{global}"
                    );
                }
            }
            checked += 1;
        }
        let _ = std::fs::remove_dir_all(sc.home.parent().unwrap());
    }
    println!("oracle: gitconfig_explain alias verdicts, messages and exit statuses equal running git <alias> in {checked} cases");
}

// ---------------------------------------------------------------------------
// identity
// ---------------------------------------------------------------------------

#[test]
fn identity_against_git() {
    let names = ["Ann", "", "  Bob  ", "<>", "Cy <x>"];
    let emails = ["ann@example.com", "", "Ann <ann@corp.example>", "bob@corp.example"];
    let mut checked = 0;
    for seed in 0..80u64 {
        let mut r = Rng::new(0x6964_0000 + seed);
        let sc = Scene::new("gci");
        sc.init("main");
        let mut global = String::new();
        let mut local = String::new();
        for sec in ["user", "author", "committer"] {
            for (field, pool) in [("name", &names[..]), ("email", &emails[..])] {
                if r.chance(45) {
                    let target = if r.chance(50) { &mut global } else { &mut local };
                    target.push_str(&format!("[{sec}]\n\t{field} = \"{}\"\n", r.pick(pool)));
                }
            }
        }
        if r.chance(15) {
            global.push_str("[user]\n\tuseConfigOnly = true\n");
        }
        write(&sc.home, ".gitconfig", global.as_bytes());
        let cfg_path = sc.root.join(".git/config");
        let mut existing = std::fs::read_to_string(&cfg_path).unwrap();
        existing.push_str(&local);
        std::fs::write(&cfg_path, existing).unwrap();
        // A name in any of the three sections, an empty one too: git then does not take the machine's.
        let named = global.contains("name = ") || local.contains("name = ");
        let (_, res) = explain(sc.args(vec![("keys", strings(&["user.email"]))]), &sc.vars());
        let id = get(&res, "identity").unwrap();
        for (var, role) in [("GIT_AUTHOR_IDENT", "author"), ("GIT_COMMITTER_IDENT", "committer")] {
            let (code, out, err) = sc.git(&sc.root, &["var", var], None, &[]);
            let person = get(id, role).unwrap();
            let guessed = |field: &str| person == &Json::Null || get(person, field) == Some(&Json::Null);
            if code != 0 && String::from_utf8_lossy(&err).contains("unable to auto-detect") {
                // git guesses from the machine (here it cannot); the tool
                // leaves a guessed field null.
                assert!(guessed("email") || guessed("name"), "seed {seed} {var}: {}", mcpserve::json::to_string(id));
                checked += 1;
                continue;
            }
            if code != 0 && !named && String::from_utf8_lossy(&err).contains("empty ident name") {
                // No name is set and git took the machine's: the GECOS field of
                // the user's passwd entry, which is empty for the GitHub runner
                // user (and "root" in a container, where git var succeeds). The
                // tool cannot see that field and leaves the name null.
                assert_eq!(get(person, "name"), Some(&Json::Null), "seed {seed} {var}: {}", mcpserve::json::to_string(id));
                checked += 1;
                continue;
            }
            if code != 0 {
                // This identity cannot be made: the tool has no person for
                // it, and git commit dies (with this message when it is the
                // author's, which git works out first, or the author is fine).
                assert_eq!(person, &Json::Null, "seed {seed} {var}\n{global}{local}");
                let msg = String::from_utf8_lossy(&err).lines().find(|l| l.starts_with("fatal: ")).unwrap_or("").to_string();
                let dies = get(id, "dies").and_then(text);
                if role == "author" || get(id, "author") != Some(&Json::Null) {
                    assert_eq!(dies.as_deref(), Some(msg.as_str()), "seed {seed} {var}\n{global}{local}");
                } else {
                    assert!(dies.is_some());
                }
                checked += 1;
                continue;
            }
            let line = String::from_utf8_lossy(&out).trim_end().to_string();
            assert_ne!(person, &Json::Null, "seed {seed} {var}: git writes {line}\n{global}{local}");
            // "Name <email> 1700000000 +0000"
            let ident = line.rsplitn(3, ' ').nth(2).unwrap_or("").to_string();
            if let (Some(name), Some(email)) = (get(person, "name").and_then(text), get(person, "email").and_then(text)) {
                assert_eq!(format!("{name} <{email}>"), ident, "seed {seed} {var}\n{global}{local}");
                checked += 1;
            }
        }
        let _ = std::fs::remove_dir_all(sc.home.parent().unwrap());
    }
    println!("oracle: gitconfig_explain author and committer equal git var GIT_AUTHOR_IDENT / GIT_COMMITTER_IDENT (or git's death) in {checked} cases");
}

// ---------------------------------------------------------------------------
// documented traps
// ---------------------------------------------------------------------------

fn include_at<'a>(res: &'a Json, line: usize) -> &'a Json {
    arr_of(res, "includes").iter().find(|i| num_of(get(i, "location").unwrap(), "line") == line).unwrap()
}

#[test]
fn documented_gitdir_without_trailing_slash() {
    let sc = Scene::new("gcd");
    sc.init("main");
    write(&sc.home, ".gitconfig", b"[user]\n\temail = ann@personal.example\n[includeIf \"gitdir:~/work\"]\n\tpath = .gitconfig-work\n");
    write(&sc.home, ".gitconfig-work", b"[user]\n\temail = ann@corp.example\n");
    let (summary, res) = explain(sc.args(vec![("keys", strings(&["user.email"]))]), &sc.vars());
    let inc = include_at(&res, 4);
    assert_eq!(str_of(inc, "outcome"), "condition_false");
    assert!(str_of(inc, "why").contains("write gitdir:~/work/ to cover every repository below it"), "{}", str_of(inc, "why"));
    assert!(summary.starts_with("user.email = ann@personal.example, from ~/.gitconfig:2 (global config)."), "{summary}");
    assert!(summary.contains("Not applied: includeIf \"gitdir:~/work\" at ~/.gitconfig:4"), "{summary}");

    write(&sc.home, ".gitconfig", b"[user]\n\temail = ann@personal.example\n[includeIf \"gitdir:~/work/\"]\n\tpath = .gitconfig-work\n");
    let (summary, res) = explain(sc.args(vec![("keys", strings(&["user.email"]))]), &sc.vars());
    assert_eq!(str_of(include_at(&res, 4), "outcome"), "read");
    assert!(
        summary.starts_with("user.email = ann@corp.example, from ~/.gitconfig-work:2, included by ~/.gitconfig:4 (includeIf \"gitdir:~/work/\") (global config); git reads files in the order system, global, local, worktree"),
        "{summary}"
    );
    let key = &arr_of(&res, "keys")[0];
    let effective: Vec<bool> = arr_of(key, "values").iter().map(|v| bool_of(v, "effective")).collect();
    assert_eq!(effective, [false, true]);
    // git agrees.
    let (_, out, _) = sc.git(&sc.root, &["config", "--get", "user.email"], None, &[]);
    assert_eq!(String::from_utf8_lossy(&out).trim(), "ann@corp.example");
}

#[test]
fn documented_include_placement_and_missing_files() {
    let sc = Scene::new("gcm");
    sc.init("main");
    // The include comes before [user]: the global user.email wins.
    write(&sc.home, ".gitconfig", b"[includeIf \"gitdir:~/work/\"]\n\tpath = .gitconfig-work\n[user]\n\temail = ann@personal.example\n[include]\n\tpath = no-such-file\n");
    write(&sc.home, ".gitconfig-work", b"[user]\n\temail = ann@corp.example\n");
    let (summary, res) = explain(sc.args(vec![("keys", strings(&["user.email"]))]), &sc.vars());
    assert!(summary.starts_with("user.email = ann@personal.example, from ~/.gitconfig:4 (global config); git reads files in the order"), "{summary}");
    assert!(summary.contains("it overrides 1 earlier value: ~/.gitconfig-work:2 (ann@corp.example)"), "{summary}");
    let missing = include_at(&res, 6);
    assert_eq!(str_of(missing, "outcome"), "missing");
    assert!(str_of(missing, "why").contains("does not exist, and git skips a missing include without a word (the relative path no-such-file is taken from the directory of ~/.gitconfig"));
}

#[test]
fn documented_author_beats_user() {
    let sc = Scene::new("gca2");
    sc.init("main");
    write(&sc.home, ".gitconfig", b"[user]\n\tname = Ann\n[author]\n\temail = ann@corp.example\n");
    let cfg = sc.root.join(".git/config");
    let mut c = std::fs::read_to_string(&cfg).unwrap();
    c.push_str("[user]\n\temail = ann@oss.example\n");
    std::fs::write(&cfg, c).unwrap();
    let (summary, res) = explain(sc.args(vec![("keys", strings(&["user.email"]))]), &sc.vars());
    assert!(summary.contains("git commit writes author Ann <ann@corp.example> and committer Ann <ann@oss.example>."), "{summary}");
    assert!(summary.contains("Note: author.email at ~/.gitconfig:4 beats user.email at .git/config"), "{summary}");
    let id = get(&res, "identity").unwrap();
    assert_eq!(str_of(get(id, "author").unwrap(), "email"), "ann@corp.example");
}

#[test]
fn documented_scope_secrets_errors_and_suggestions() {
    let sc = Scene::new("gcs");
    sc.init("main");
    write(
        &sc.home,
        ".gitconfig",
        b"[http]\n\textraHeader = Authorization: Bearer abc123secret\n[remote \"x\"]\n\turl = https://ann:hunter2@git.example/r.git\n",
    );
    let cfg = sc.root.join(".git/config");
    let mut c = std::fs::read_to_string(&cfg).unwrap();
    c.push_str("[safe]\n\tdirectory = *\n");
    std::fs::write(&cfg, c).unwrap();
    let (_, res) = explain(sc.args(vec![("keys", strings(&["safe.directory", "http.extraHeader", "remote.x.url", "user.mail"]))]), &sc.vars());
    let keys = arr_of(&res, "keys");
    assert!(!bool_of(&keys[0], "found"));
    assert!(!bool_of(&arr_of(&keys[0], "values")[0], "read_by_git"));
    assert!(str_of(&keys[0], "explanation").contains("only from the system and global config"), "{}", str_of(&keys[0], "explanation"));
    assert_eq!(str_of(&keys[1], "value"), "Authorization: Bearer ****");
    assert_eq!(str_of(&keys[2], "value"), "https://ann:****@git.example/r.git");
    assert!(arr_of(&keys[1], "findings").iter().any(|f| str_of(f, "kind") == "PlaintextSecret"));
    assert_eq!(str_of(&keys[3], "suggestion"), "user.email");
    assert!(!mcpserve::json::to_string(&res).contains("abc123secret") && !mcpserve::json::to_string(&res).contains("hunter2"));
    assert_eq!(mask_userinfo("see https://u:p@h/x and ssh://a@b/c"), "see https://u:****@h/x and ssh://a@b/c");

    // A key git refuses, and a file git cannot read.
    let (_, res) = explain(sc.args(vec![("keys", strings(&["nodot"]))]), &sc.vars());
    assert_eq!(str_of(&arr_of(&res, "keys")[0], "error"), "key does not contain a section");
    let mut c = std::fs::read_to_string(&cfg).unwrap();
    c.push_str("[broken\n");
    std::fs::write(&cfg, c).unwrap();
    let (summary, res) = explain(sc.args(vec![("keys", strings(&["safe.directory"]))]), &sc.vars());
    let (code, _, err) = sc.git(&sc.root, &["status"], None, &[]);
    assert_eq!(code, 128);
    let e = get(&res, "error").unwrap();
    assert_eq!(str_of(e, "message"), String::from_utf8_lossy(&err).lines().next().unwrap());
    assert!(summary.starts_with("git stops reading its configuration: fatal: bad config line"), "{summary}");
}

#[test]
fn documented_overview_lists_what_breaks() {
    let sc = Scene::new("gco");
    sc.init("main");
    write(&sc.home, ".gitconfig", b"[alias]\n\tlg = --no-pager log\n\tstatus = status -s\n\tco = checkout\n[core]\n\tfileMode = flase\n[push]\n\tdefault = currnet\n");
    let (summary, res) = explain(sc.args(vec![]), &sc.vars());
    let names: Vec<&str> = arr_of(&res, "aliases").iter().map(|a| str_of(a, "name")).collect();
    assert_eq!(names, ["lg", "status"]);
    let kinds: Vec<&str> = arr_of(&res, "findings").iter().map(|f| str_of(f, "kind")).collect();
    assert!(kinds.contains(&"BadValue") && kinds.contains(&"BadAlias"), "{kinds:?}");
    assert!(arr_of(&res, "findings").iter().any(|f| str_of(f, "message").contains("did you mean 'current'?")));
    assert!(summary.starts_with("git reads 2 config files here (~/.gitconfig, .git/config); "), "{summary}");
    assert!(summary.contains("2 aliases git cannot run or never runs."), "{summary}");
    let files: Vec<(String, bool)> = arr_of(&res, "files").iter().map(|f| (str_of(f, "file").to_string(), bool_of(f, "exists"))).collect();
    assert_eq!(files, [("~/.config/git/config".to_string(), false), ("~/.gitconfig".to_string(), true), (".git/config".to_string(), true)]);
}

#[test]
fn documented_credential_sections_that_do_not_apply() {
    let sc = Scene::new("gcn");
    sc.init("main");
    write(&sc.home, ".gitconfig", b"[credential \"https://github.com/corp\"]\n\thelper = store\n[credential \"https://*.example.com\"]\n\thelper = cache\n[credential \"git.example.com\"]\n\thelper = manager\n");
    let (summary, res) = explain(sc.args(vec![("url", s("https://github.com/other/repo.git"))]), &sc.vars());
    let c = get(get(&res, "url").unwrap(), "credential").unwrap();
    assert!(arr_of(c, "helpers").is_empty());
    let why: Vec<&str> = arr_of(c, "not_applied").iter().map(|m| str_of(m, "why")).collect();
    assert_eq!(why, ["its path does not cover this URL's path"]);
    assert!(summary.contains("git runs no credential helper for https://github.com/other/repo.git and prompts Username for 'https://github.com':"), "{summary}");
    let (_, res) = explain(sc.args(vec![("url", s("https://git.example.com/x"))]), &sc.vars());
    let c = get(get(&res, "url").unwrap(), "credential").unwrap();
    let helpers: Vec<&str> = arr_of(c, "helpers").iter().map(|h| str_of(h, "helper")).collect();
    assert_eq!(helpers, ["cache", "manager"]);
    assert!(bool_of(&arr_of(c, "helpers")[1], "partial_url"));
}

#[test]
fn argument_errors() {
    let sc = Scene::new("gce");
    sc.init("main");
    let server = devfacts::server();
    let r = server.call("gitconfig_explain", &obj(vec![("root", s(sc.root.display().to_string())), ("git_version", s("latest"))])).unwrap();
    assert!(r.is_error && r.summary.contains("expected a version"), "{}", r.summary);
    let r = server.call("gitconfig_explain", &obj(vec![("root", s("/no/such/dir"))])).unwrap();
    assert!(r.is_error, "{}", r.summary);
}
