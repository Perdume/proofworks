//! `proofkit mcp`, end to end: the built binary as a client starts it, real
//! directories, both generations of the protocol.

use proofkit::json::{self, Json};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// A directory of its own for one test, below cargo's directory for test files.
struct Tree {
    root: PathBuf,
}

impl Tree {
    fn new(name: &str) -> Tree {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("mcp-{name}"));
        // What an earlier run left behind.
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("a directory for the test");
        Tree { root: root.canonicalize().expect("the directory exists") }
    }

    fn file(&self, path: &str, content: impl AsRef<[u8]>) -> &Tree {
        let full = self.root.join(path);
        std::fs::create_dir_all(full.parent().expect("a file has a parent")).expect("the directory of the file");
        std::fs::write(full, content).expect("the file");
        self
    }

    fn path(&self, below: &str) -> String {
        self.root.join(below).to_str().expect("a UTF-8 path").to_string()
    }
}

/// `proofkit ARGS...` started in `dir`, with no git configuration of the
/// machine and no project named by a client unless `project` gives one.
fn command(dir: &Path, args: &[&str], project: Option<&Path>) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_proofkit"));
    command.args(args).current_dir(dir).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    command.env("GIT_CONFIG_NOSYSTEM", "1").env("GIT_CONFIG_GLOBAL", dir.join("no-such-config")).env("XDG_CONFIG_HOME", dir.join("no-such-dir")).env("HOME", dir.join("no-such-home"));
    match project {
        Some(project) => command.env("CLAUDE_PROJECT_DIR", project),
        None => command.env_remove("CLAUDE_PROJECT_DIR"),
    };
    command
}

/// Start the server in `dir`, send it `lines`, close its input and return
/// what it wrote: the messages on standard output, the text on standard
/// error, the exit status.
fn converse(dir: &Path, args: &[&str], project: Option<&Path>, lines: &[String]) -> (Vec<Json>, String, i32) {
    let mut child = command(dir, &[&["mcp"], args].concat(), project).spawn().expect("the binary starts");
    let mut stdin = child.stdin.take().expect("piped");
    for line in lines {
        writeln!(stdin, "{line}").expect("the server reads its input");
    }
    drop(stdin);
    let out = child.wait_with_output().expect("the server exits");
    let stdout = String::from_utf8(out.stdout).expect("UTF-8 output");
    let messages = stdout.lines().map(|line| json::parse(line).unwrap_or_else(|| panic!("standard output carries something that is not JSON: {line}"))).collect();
    (messages, String::from_utf8(out.stderr).expect("UTF-8 errors"), out.status.code().expect("an exit status"))
}

/// A `tools/call` request of the stateless protocol.
fn call(id: usize, tool: &str, arguments: &str) -> String {
    format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"tools/call","params":{{"_meta":{{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}},"name":"{tool}","arguments":{arguments}}}}}"#)
}

/// One call in a server of its own: the summary, the structured result,
/// whether it is an error.
fn one(tree: &Tree, tool: &str, arguments: &str) -> (String, Json, bool) {
    let (messages, stderr, status) = converse(&tree.root, &[], None, &[call(1, tool, arguments)]);
    assert_eq!((messages.len(), stderr.as_str(), status), (1, "", 0), "{messages:?}");
    result(&messages[0])
}

/// The parts of a `tools/call` result.
fn result(message: &Json) -> (String, Json, bool) {
    let result = json::get(message, "result").unwrap_or_else(|| panic!("not a result: {}", json::to_string(message)));
    let content = json::get(result, "content").and_then(json::as_array).expect("content");
    let summary = json::get(&content[0], "text").and_then(json::as_str).expect("the first block is the summary").to_string();
    let structured = json::get(result, "structuredContent").cloned().unwrap_or(Json::Null);
    if structured != Json::Null {
        // The second block is the same data as text, for a client that
        // reads no structured content.
        let text = json::get(&content[1], "text").and_then(json::as_str).expect("the second block");
        assert_eq!(json::parse(text).as_ref(), Some(&structured));
    }
    (summary, structured, json::get(result, "isError").and_then(json::as_bool).expect("isError is always sent"))
}

fn text<'a>(value: &'a Json, key: &str) -> &'a str {
    json::get(value, key).and_then(json::as_str).unwrap_or_else(|| panic!("no text {key} in {}", json::to_string(value)))
}

fn number(value: &Json, key: &str) -> usize {
    match json::get(value, key) {
        Some(Json::Number(number)) => *number as usize,
        _ => panic!("no number {key} in {}", json::to_string(value)),
    }
}

fn truth(value: &Json, key: &str) -> bool {
    json::get(value, key).and_then(json::as_bool).unwrap_or_else(|| panic!("no boolean {key} in {}", json::to_string(value)))
}

/// The paths of the files a `scan_files` result lists.
fn paths(structured: &Json) -> Vec<String> {
    json::get(structured, "files").and_then(json::as_array).expect("files").iter().map(|file| text(file, "path").to_string()).collect()
}

const ENV: &str = "DB_PASS=p@ss#word\n";

#[test]
fn a_client_of_either_generation_is_served() {
    let tree = Tree::new("conversation");
    tree.file(".env", ENV).file("notes.txt", "x");

    // 2025: the handshake, then requests without a version of their own.
    let legacy = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#.to_string(),
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#.to_string(),
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#.to_string(),
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"check_value","arguments":{"kind":"int","value":"010"}}}"#.to_string(),
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"scan_files","arguments":{}}}"#.to_string(),
        r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"no_such_tool","arguments":{}}}"#.to_string(),
        r#"{"jsonrpc":"2.0","id":6,"method":"ping"}"#.to_string(),
    ];
    let (messages, stderr, status) = converse(&tree.root, &[], None, &legacy);
    assert_eq!((stderr.as_str(), status), ("", 0));
    // The notification has no answer; every request has one, in order.
    let ids: Vec<usize> = messages.iter().map(|message| number(message, "id")).collect();
    assert_eq!(ids, [1, 2, 3, 4, 5, 6]);
    let hello = json::get(&messages[0], "result").expect("initialize is answered");
    assert_eq!(text(hello, "protocolVersion"), "2025-11-25");
    assert_eq!(text(json::get(hello, "serverInfo").unwrap(), "name"), "proofkit");
    assert_eq!(text(json::get(hello, "serverInfo").unwrap(), "version"), proofkit::VERSION);
    assert!(text(hello, "instructions").starts_with("proofkit answers one question"));
    let tools = json::get(json::get(&messages[1], "result").unwrap(), "tools").and_then(json::as_array).unwrap();
    let names: Vec<&str> = tools.iter().map(|tool| text(tool, "name")).collect();
    // proofkit's own nine, then every devfacts tool: one server for both.
    let own = proofkit::mcp::OWN_TOOLS.len();
    assert_eq!(names[..own], ["check_value", "scan_files", "scan_text", "canonical_form", "explain_rule", "find_secrets", "mask_secrets", "quote_shell_words", "split_shell_words"]);
    // Only the read-only devfacts tools: this server never writes a file.
    let devfacts: Vec<String> = devfacts::tools::all().into_iter().filter(proofkit::mcp::served).map(|tool| tool.name).collect();
    assert_eq!(names[own..], devfacts);
    assert!(!names.contains(&"patch_apply") && names.contains(&"diff_unique"));
    for tool in tools {
        let hints = json::get(tool, "annotations").expect("annotations");
        assert!(truth(hints, "readOnlyHint") && !truth(hints, "destructiveHint"), "{} is not read-only", text(tool, "name"));
    }
    for name in ["gitignore_check", "codeowners_lookup", "editorconfig_resolve", "cron_schedule", "lockfile_diff"] {
        assert!(names.contains(&name), "{name}");
    }
    assert!(text(hello, "instructions").contains("The devfacts tools of this server: "));
    for tool in &tools[..own] {
        let hints = json::get(tool, "annotations").expect("annotations");
        assert!(truth(hints, "readOnlyHint") && !truth(hints, "destructiveHint") && truth(hints, "idempotentHint") && !truth(hints, "openWorldHint"), "{}", text(tool, "name"));
        assert!(json::get(tool, "outputSchema").is_some());
    }
    let (summary, structured, is_error) = result(&messages[2]);
    assert_eq!(summary, "DIVERGENT: Go, Python, JavaScript and C do not read this the same way. Findings: int/leading-zero-octal (high).");
    assert!(!is_error && !truth(&structured, "ok"));
    let (summary, structured, is_error) = result(&messages[3]);
    assert_eq!(summary, "1 finding in 1 of 1 file checked: 1 high.");
    assert!(!is_error && paths(&structured) == [".env"]);
    assert_eq!(json::get(json::get(&messages[4], "error").expect("an unknown tool is a protocol error"), "code"), Some(&Json::Number(-32602.0)));
    assert!(json::get(&messages[5], "result").is_some());

    // 2026: no handshake; every request says which protocol it speaks.
    let modern = [
        r#"{"jsonrpc":"2.0","id":"a","method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}}"#.to_string(),
        call(2, "scan_text", r#"{"kind":"env","content":"DB_PASS=p@ss#word\n"}"#),
        call(3, "canonical_form", r#"{"form":"ip","text":"2001:0DB8:0:0:0:0:0:1"}"#),
        call(4, "explain_rule", r#"{"rule":"env/unquoted-hash"}"#),
        call(5, "check_value", r#"{"kind":"url"}"#),
        "this line is not JSON".to_string(),
        call(6, "check_value", r#"{"kind":"hex","value":"dead beef"}"#),
    ];
    let (messages, stderr, status) = converse(&tree.root, &[], None, &modern);
    assert_eq!((messages.len(), stderr.as_str(), status), (7, "", 0));
    let discovered = json::get(&messages[0], "result").expect("server/discover is answered");
    assert!(json::to_string(discovered).contains("2026-07-28"));
    assert_eq!(result(&messages[1]).0, "1 finding: 1 high.");
    assert_eq!(result(&messages[2]).0, "Canonical ip: 2001:db8::1");
    assert!(result(&messages[3]).0.starts_with("env/unquoted-hash: "));
    // Arguments that do not fit are for the model to fix: a tool error.
    let (summary, _, is_error) = result(&messages[4]);
    assert!(is_error && summary.contains("value"), "{summary}");
    // A line that is not a message is answered, and the server goes on.
    assert!(json::get(&messages[5], "error").is_some());
    assert!(result(&messages[6]).0.starts_with("DIVERGENT: "));
}

#[test]
fn scan_files_reads_nothing_outside_the_root() {
    let tree = Tree::new("root");
    tree.file("project/.env", ENV).file("project/sub/app.env", ENV).file("project/sub/deep/x.toml", "a = 1\n").file("outside/secret.env", ENV);
    let project = Tree { root: tree.root.join("project") };
    let refused = |paths: &str| {
        let (summary, structured, is_error) = one(&project, "scan_files", &format!(r#"{{"paths":[{paths}]}}"#));
        assert!(is_error && structured == Json::Null, "{paths}: {summary}");
        summary
    };
    assert!(refused(r#""../outside""#).contains("is outside the root"));
    assert!(refused(r#""../outside/secret.env""#).contains("is outside the root"));
    assert!(refused(r#""sub/../../outside""#).contains("is outside the root"));
    assert!(refused(&format!("\"{}\"", tree.path("outside/secret.env").replace('\\', "\\\\"))).contains("is outside the root"));
    assert!(refused(r#"".","..""#).contains("is outside the root"), "one path outside refuses the call");
    assert!(refused(r#""no-such-file.env""#).starts_with("no-such-file.env: "));
    assert!(refused(r#""""#).starts_with("a path is empty"));

    // Inside, a path may be written any way; it is shown from the root.
    let inside = |paths: &str| paths_of(&project, &format!(r#"{{"paths":[{paths}]}}"#));
    assert_eq!(inside(r#"".""#), [".env", "sub/app.env"]);
    assert_eq!(inside(r#""sub""#), ["sub/app.env"]);
    assert_eq!(inside(r#""sub/deep/../app.env""#), ["sub/app.env"]);
    assert_eq!(inside(&format!("\"{}\"", project.path("sub").replace('\\', "\\\\"))), ["sub/app.env"]);
    assert_eq!(paths_of(&project, "{}"), [".env", "sub/app.env"]);

    // A link that leads out is refused when named and not followed when found.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(tree.root.join("outside"), project.root.join("link")).expect("a symbolic link");
        std::os::unix::fs::symlink(tree.root.join("outside/secret.env"), project.root.join("linked.env")).expect("a symbolic link");
        assert!(refused(r#""link""#).contains("is outside the root"));
        assert!(refused(r#""link/secret.env""#).contains("is outside the root"));
        assert!(refused(r#""linked.env""#).contains("is outside the root"));
        assert_eq!(inside(r#"".""#), [".env", "sub/app.env"]);
    }

    // --root moves the root; a root that is no directory is a usage error.
    let (messages, _, _) = converse(&tree.root, &["--root", "outside"], None, &[call(1, "scan_files", "{}")]);
    assert_eq!(paths(&result(&messages[0]).1), ["secret.env"]);
    let (messages, stderr, status) = converse(&tree.root, &["--root", "no-such-dir"], None, &[call(1, "scan_files", "{}")]);
    assert!(messages.is_empty() && status == 2 && stderr.starts_with("proofkit: mcp: the root no-such-dir: "), "{stderr}");
}

fn paths_of(tree: &Tree, arguments: &str) -> Vec<String> {
    let (summary, structured, is_error) = one(tree, "scan_files", arguments);
    assert!(!is_error, "{summary}");
    paths(&structured)
}

#[test]
fn the_root_is_the_option_then_the_clients_project_then_the_directory() {
    let tree = Tree::new("where");
    tree.file("started/a.env", ENV).file("project/b.env", ENV).file("named/c.env", ENV);
    let started = tree.root.join("started");
    let scan = |args: &[&str], project: Option<&Path>| {
        let (messages, stderr, status) = converse(&started, args, project, &[call(1, "scan_files", "{}")]);
        assert_eq!((stderr.as_str(), status), ("", 0));
        paths(&result(&messages[0]).1)
    };
    assert_eq!(scan(&[], None), ["a.env"]);
    assert_eq!(scan(&[], Some(&tree.root.join("project"))), ["b.env"]);
    assert_eq!(scan(&["--root", "../named"], Some(&tree.root.join("project"))), ["c.env"]);
    assert_eq!(scan(&["--root=../named"], None), ["c.env"]);
}

#[test]
fn the_devfacts_tools_answer_for_the_same_root() {
    let tree = Tree::new("devfacts");
    tree.file("named/.editorconfig", "root = true\n[*.py]\nindent_size = 4\n").file("started/.editorconfig", "root = true\n[*.py]\nindent_size = 2\n");
    tree.file("other/.editorconfig", "root = true\n[*.py]\nindent_size = 8\n");
    let started = tree.root.join("started");
    let resolve = |args: &[&str], arguments: &str| {
        let (messages, stderr, status) = converse(&started, args, None, &[call(1, "editorconfig_resolve", arguments)]);
        assert_eq!((stderr.as_str(), status), ("", 0));
        let (summary, _, is_error) = result(&messages[0]);
        assert!(!is_error, "{summary}");
        summary
    };
    // Without --root, the directory the server is started in, as for scan_files.
    assert_eq!(resolve(&[], r#"{"paths":["a.py"]}"#), "a.py: indent_size=2 tab_width=2");
    // --root moves every tool, the devfacts ones included.
    assert_eq!(resolve(&["--root", "../named"], r#"{"paths":["a.py"]}"#), "a.py: indent_size=4 tab_width=4");
    // A call that names its own root keeps it.
    let other = tree.path("other");
    assert_eq!(resolve(&["--root", "../named"], &format!(r#"{{"root":{},"paths":["a.py"]}}"#, json::to_string(&json::s(other)))), "a.py: indent_size=8 tab_width=8");
}

#[test]
fn a_value_on_disk_never_reaches_a_result() {
    let tree = Tree::new("values");
    tree.file(".env", "TOKEN=s3cr3t-marker#x\n").file("data.csv", "id,note\r\n1,\"s3cr3t-marker\rx\"\r\n").file("ids.json", "{\"s3cr3t-marker\": 9007199254740993}\n");
    tree.file(".gitmodules", "[submodule \"x\"]\n\tpath = x\n\turl = https://user:s3cr3t-marker@example.com/x.git\n");
    let (messages, _, _) = converse(&tree.root, &[], None, &[call(1, "scan_files", r#"{"notes":true}"#), call(2, "scan_files", r#"{"show_values":true}"#)]);
    let line = json::to_string(&messages[0]);
    let (summary, structured, is_error) = result(&messages[0]);
    assert!(!is_error && number(&structured, "checked") == 4 && paths(&structured).len() == 4, "{summary}");
    assert!(!line.contains("s3cr3t"), "{line}");
    // The caller cannot ask for the values of files on disk.
    let (summary, _, is_error) = result(&messages[1]);
    assert!(is_error && summary.contains("show_values"), "{summary}");
}

/// A token of the form GitHub issues, thirty characters and their CRC-32,
/// made when the test runs: no credential of any form is written in this
/// repository.
fn github_token(seed: u64) -> String {
    const ALPHABET: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    let mut state = seed;
    let mut next = || {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ALPHABET[(state >> 33) as usize % 62] as char
    };
    let body: String = (0..30).map(|_| next()).collect();
    format!("ghp_{body}{}", String::from_utf8_lossy(&secretscan::check::base62_6(secretscan::check::crc32(body.as_bytes()))))
}

#[test]
fn a_secret_in_a_text_never_reaches_a_result() {
    let tree = Tree::new("secrets");
    let (token, other) = (github_token(41), github_token(42));
    let password = &github_token(43)[4..24];
    let text = format!("deploy failed\nGH_TOKEN={token}\nmirror: https://ci:{password}@git.example.com/app.git\nretry with {other}\nand again with {token}\n");
    let arguments = |extra: &str| format!(r#"{{"text":{}{extra}}}"#, json::to_string(&json::s(text.as_str())));
    let lines = [call(1, "find_secrets", &arguments("")), call(2, "mask_secrets", &arguments("")), call(3, "mask_secrets", &arguments(r#","mode":"full""#)), call(4, "mask_secrets", &arguments(r#","mode":"token""#)), call(5, "mask_secrets", &arguments(r#","mode":"token","return_map":true"#))];
    let (messages, stderr, status) = converse(&tree.root, &[], None, &lines);
    assert_eq!((messages.len(), stderr.as_str(), status), (5, "", 0));

    let (summary, structured, is_error) = result(&messages[0]);
    assert!(!is_error && !truth(&structured, "ok"));
    assert_eq!(summary, "4 secrets: 3 valid, 1 unverifiable (github at 2:10, url_password at 3:20, github at 4:12, github at 5:16).");
    let (summary, structured, _) = result(&messages[1]);
    assert_eq!(summary, "4 values masked: 3 valid, 1 unverifiable.");
    assert_eq!(text_of(&structured), format!("deploy failed\nGH_TOKEN=ghp_********{}\nmirror: https://ci:********@git.example.com/app.git\nretry with ghp_********{}\nand again with ghp_********{}\n", &token[36..], &other[36..], &token[36..]));
    assert_eq!(text_of(&result(&messages[2]).1), "deploy failed\nGH_TOKEN=[GITHUB_TOKEN]\nmirror: https://ci:[URL_PASSWORD]@git.example.com/app.git\nretry with [GITHUB_TOKEN]\nand again with [GITHUB_TOKEN]\n");
    // The same value, the same number; and nothing that turns a number back into a value.
    assert_eq!(text_of(&result(&messages[3]).1), "deploy failed\nGH_TOKEN=[GITHUB_TOKEN_1]\nmirror: https://ci:[URL_PASSWORD_1]@git.example.com/app.git\nretry with [GITHUB_TOKEN_2]\nand again with [GITHUB_TOKEN_1]\n");
    let (summary, structured, is_error) = result(&messages[4]);
    assert!(is_error && structured == Json::Null && summary.contains("return_map"), "{summary}");

    // Not in the sentence, not in the data, not in the copy of the data as
    // text: no line the server wrote carries a value, or the part of one
    // that a preview leaves out.
    for message in &messages {
        let line = json::to_string(message);
        for secret in [token.as_str(), other.as_str(), password] {
            assert!(!line.contains(secret) && !line.contains(&secret[4..secret.len() - 4]), "{secret} in {line}");
        }
    }
}

/// The `masked` text of a `mask_secrets` result.
fn text_of(structured: &Json) -> String {
    text(structured, "masked").to_string()
}

#[test]
fn one_call_does_a_bounded_amount_of_work() {
    let tree = Tree::new("bounded");
    for index in 0..proofkit::mcp::MAX_FILES + 50 {
        tree.file(&format!("many/{:02}/{index:05}.json", index % 100), "{}");
    }
    tree.file("big/table.csv", "a,b\n".repeat(600_000)).file("big/lock.json", format!("[{}0]", "0,".repeat(2_200_000)));
    tree.file("loud/a.env", (0..30).map(|index| format!("K{index}=x#1\n")).collect::<String>()).file("loud/b.json", "[9007199254740993]\n").file("loud/c.toml", "x = 9007199254740993\n").file("loud/readme.md", "x");

    // More files than one call checks: the result says so and is not ok.
    let (summary, structured, is_error) = one(&tree, "scan_files", r#"{"paths":["many"]}"#);
    assert!(!is_error);
    assert_eq!(summary, format!("{} files checked: no findings. INCOMPLETE: 50 files not reached, one call checks at most 10000 files or 64 MiB; narrow paths or only.", proofkit::mcp::MAX_FILES));
    assert_eq!((number(&structured, "checked"), number(&structured, "not_checked")), (proofkit::mcp::MAX_FILES, 50));
    assert!(!truth(&structured, "complete") && !truth(&structured, "ok"));
    let (_, narrowed, _) = one(&tree, "scan_files", r#"{"paths":["many/07"]}"#);
    assert!(truth(&narrowed, "complete") && truth(&narrowed, "ok") && json::get(&narrowed, "not_checked").is_none());

    // Data too large to compare is left alone and listed, as on the command line.
    let (summary, structured, _) = one(&tree, "scan_files", r#"{"paths":["big"]}"#);
    assert_eq!(summary, "0 files checked: no findings. 2 files left alone (see skipped).");
    let skipped: Vec<(String, String)> = json::get(&structured, "skipped").and_then(json::as_array).unwrap().iter().map(|file| (text(file, "path").to_string(), text(file, "why").to_string())).collect();
    assert_eq!(skipped, [("big/lock.json".to_string(), "over 4 MiB".to_string()), ("big/table.csv".to_string(), "more than 250,000 cells".to_string())]);
    assert!(truth(&structured, "complete") && truth(&structured, "ok"));

    // The list is cut at `limit`, the most severe first; the counts are whole.
    let (summary, structured, _) = one(&tree, "scan_files", r#"{"paths":["loud","loud/readme.md"],"limit":3}"#);
    assert_eq!(summary, "32 findings in 3 of 3 files checked: 31 high, 1 medium. 29 findings not listed (see not_listed; narrow paths or only, or raise limit). 1 file of no known kind (see unrecognized; scan_text reads text as a kind you name).");
    let counts = json::get(&structured, "counts").unwrap();
    assert_eq!((number(counts, "high"), number(counts, "medium"), number(counts, "low")), (31, 1, 0));
    assert_eq!(paths(&structured), ["loud/a.env"]);
    assert_eq!(json::to_string(json::get(&structured, "not_listed").unwrap()), r#"[{"rule":"env/unquoted-hash","severity":"high","count":27},{"rule":"json/unsafe-integer","severity":"high","count":1},{"rule":"toml/big-integer","severity":"medium","count":1}]"#);
    assert_eq!(json::to_string(json::get(&structured, "unrecognized").unwrap()), r#"["loud/readme.md"]"#);
    // `only`, `exclude` and `disable` narrow the run.
    let (summary, structured, _) = one(&tree, "scan_files", r#"{"paths":["loud"],"only":["json","toml"],"disable":["toml/*"]}"#);
    assert_eq!(summary, "1 finding in 1 of 2 files checked: 1 high.");
    assert_eq!(paths(&structured), ["loud/b.json"]);
    assert_eq!(paths_of(&tree, r#"{"paths":["loud"],"exclude":["*.env","/b.json"]}"#), ["loud/c.toml"]);
    let (summary, _, is_error) = one(&tree, "scan_files", r#"{"disable":["toml/big-integre"]}"#);
    assert!(is_error && summary.starts_with("disable: 'toml/big-integre' is not a rule of scan_files"), "{summary}");
}

#[test]
fn the_server_can_be_tried_without_a_client() {
    let tree = Tree::new("by-hand");
    tree.file(".env", ENV);
    let run = |args: &[&str], stdin: &str| {
        let mut child = command(&tree.root, args, None).spawn().expect("the binary starts");
        child.stdin.take().expect("piped").write_all(stdin.as_bytes()).expect("the binary reads its input");
        let out = child.wait_with_output().expect("the binary exits");
        (out.status.code().expect("an exit status"), String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
    };
    let (status, out, _) = run(&["mcp", "tools"], "");
    assert_eq!(status, 0);
    let listed: Vec<&str> = out.lines().map(|line| line.split_whitespace().next().unwrap()).collect();
    assert_eq!(listed[..proofkit::mcp::OWN_TOOLS.len()], proofkit::mcp::OWN_TOOLS);
    assert_eq!(listed.len(), proofkit::mcp::OWN_TOOLS.len() + devfacts::tools::all().into_iter().filter(proofkit::mcp::served).count());
    let (_, out, _) = run(&["mcp", "tools", "--json"], "");
    assert_eq!(json::parse(out.trim_end()).as_ref().and_then(json::as_array).map(<[Json]>::len), Some(listed.len()));

    let (status, out, err) = run(&["mcp", "call", "canonical_form", r#"{"form":"url","text":"HTTP://EXAMPLE.com:80/a/../b"}"#], "");
    assert_eq!((status, err.as_str()), (0, ""));
    assert_eq!(out, "Canonical url: http://example.com/b\n{\n  \"form\": \"url\",\n  \"canonical\": \"http://example.com/b\",\n  \"changed\": true\n}\n");
    // --summary: the sentence alone, as scripts and skills quote it.
    let (status, out, _) = run(&["mcp", "call", "--summary", "canonical_form", r#"{"form":"url","text":"HTTP://EXAMPLE.com:80/a/../b"}"#], "");
    assert_eq!((status, out.as_str()), (0, "Canonical url: http://example.com/b\n"));
    // The arguments may come on standard input.
    let (status, out, _) = run(&["mcp", "call", "--json", "scan_files"], "{}\n");
    assert_eq!(status, 0);
    let object = json::parse(out.trim_end()).expect("one JSON object");
    assert!(!truth(&object, "isError") && text(&object, "summary") == "1 finding in 1 of 1 file checked: 1 high.");
    assert_eq!(paths(json::get(&object, "structuredContent").unwrap()), [".env"]);
    // A tool error is exit status 1; a mistake on the command line is 2.
    let (status, out, _) = run(&["mcp", "call", "canonical_form", r#"{"form":"ip","text":"0177.0.0.1"}"#], "");
    assert!(status == 1 && out.starts_with("ip: no canonical form: "), "{out}");
    for (args, says) in [
        (&["mcp", "call", "no_such_tool", "{}"][..], "mcp call: no tool 'no_such_tool' (check_value, scan_files, scan_text, canonical_form, explain_rule, find_secrets, mask_secrets, quote_shell_words, split_shell_words, gitignore_check, "),
        (&["mcp", "call", "check_value", "[1]"][..], "mcp call: the arguments must be one JSON object"),
        (&["mcp", "serve"][..], "mcp: 'proofkit mcp' serves"),
        (&["check", "int", "--root", ".", "1"][..], "--root is an option of 'proofkit mcp'"),
        (&["mcp", "--notes"][..], "--notes is an option of 'proofkit scan'"),
        (&["check", "int", "--summary", "1"][..], "--summary is an option of 'proofkit mcp call'"),
        (&["mcp", "tools", "--summary"][..], "--summary is an option of 'proofkit mcp call'"),
        (&["mcp", "call", "--summary", "--json", "explain_rule", "{}"][..], "--summary and --json cannot be combined"),
    ] {
        let (status, out, err) = run(args, "");
        assert!(status == 2 && out.is_empty() && err.starts_with(&format!("proofkit: {says}")), "{args:?}: {err}");
    }
    let (status, out, _) = run(&["mcp", "--help"], "");
    assert!(status == 0 && out.starts_with("proofkit mcp [--root DIR]\n") && out.contains("claude mcp add proofkit -- proofkit mcp") && out.lines().all(|line| line.chars().count() <= 80), "{out}");
}
