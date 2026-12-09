//! End to end: the `devfacts mcp` binary over stdio, as an MCP client sees it.

mod common;
use common::*;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

struct Session {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Session {
    fn start(root: &std::path::Path) -> Session {
        let mut child = Command::new(env!("CARGO_BIN_EXE_devfacts"))
            .arg("mcp")
            .env("CLAUDE_PROJECT_DIR", root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Session { child, stdin, stdout }
    }

    fn send(&mut self, line: &str) {
        writeln!(self.stdin, "{line}").unwrap();
        self.stdin.flush().unwrap();
    }

    fn request(&mut self, line: &str) -> Json {
        self.send(line);
        let mut reply = String::new();
        self.stdout.read_line(&mut reply).unwrap();
        assert!(reply.ends_with('\n'), "one message per line: {reply:?}");
        jcs::parse(reply.trim_end()).unwrap_or_else(|_| panic!("a JSON reply: {reply}"))
    }

    fn finish(mut self) {
        drop(self.stdin);
        let mut rest = String::new();
        std::io::Read::read_to_string(&mut self.stdout, &mut rest).unwrap();
        assert!(rest.is_empty(), "nothing after the last reply (a notification gets no answer): {rest}");
        assert!(self.child.wait().unwrap().success(), "the server exits 0 at end of input");
    }
}

fn result(reply: &Json) -> &Json {
    get(reply, "result").unwrap_or_else(|| panic!("a result: {}", mcpserve::json::to_string(reply)))
}

#[test]
fn legacy_handshake_list_and_call() {
    let root = tmpdir("proto");
    git(&root, &["init", "-q"]);
    write(&root, ".gitignore", b"build/\n!build/keep.txt\n");
    let mut s = Session::start(&root);
    let init = s.request(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"0"}}}"#);
    let r = result(&init);
    assert_eq!(str_of(get(r, "serverInfo").unwrap(), "name"), "devfacts");
    assert!(str_of(r, "instructions").contains("gitignore_check"));
    s.send(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    let list = s.request(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#);
    let tools = arr_of(result(&list), "tools");
    assert_eq!(tools.len(), devfacts::server().tools().len());
    assert!(tools.iter().all(|t| get(t, "outputSchema").is_some() && get(t, "inputSchema").is_some()));
    let call = s.request(r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"gitignore_check","arguments":{"paths":["build/keep.txt"]}}}"#);
    let r = result(&call);
    assert_eq!(get(r, "isError").cloned().unwrap_or(Json::Bool(false)), Json::Bool(false));
    let content = arr_of(r, "content");
    assert_eq!(content.len(), 2, "the summary, then the structured result as text");
    assert!(str_of(&content[0], "text").starts_with("build/keep.txt is ignored because its directory build/ is excluded"));
    let structured = get(r, "structuredContent").unwrap();
    assert_eq!(&jcs::parse(str_of(&content[1], "text")).unwrap(), structured);
    let first = &arr_of(structured, "results")[0];
    assert_eq!(str_of(&arr_of(first, "unreachable")[0], "pattern"), "!build/keep.txt");
    assert_eq!(str_of(get(structured, "repository").unwrap(), "root"), root.to_string_lossy(), "CLAUDE_PROJECT_DIR is the default root");
    // arguments outside the input schema: a tool error the model can fix
    let bad = s.request(r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"gitignore_check","arguments":{"path":"x"}}}"#);
    assert_eq!(get(result(&bad), "isError"), Some(&Json::Bool(true)));
    // a path outside the root: also a tool error
    let out = s.request(r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"editorconfig_resolve","arguments":{"paths":["../../etc/hosts"]}}}"#);
    assert_eq!(get(result(&out), "isError"), Some(&Json::Bool(true)));
    s.finish();
    let _ = std::fs::remove_dir_all(&root);
    println!("protocol: initialize, tools/list and tools/call over stdio");
}

#[test]
fn modern_discover_and_stateless_call() {
    let root = tmpdir("proto-modern");
    write(&root, "CODEOWNERS", b"* @acme/all\n/apps/web/ @acme/web\n");
    let mut s = Session::start(&root);
    let meta = r#""_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}"#;
    let disc = s.request(&format!(r#"{{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{{{meta}}}}}"#));
    let r = result(&disc);
    assert!(arr_of(r, "supportedVersions").contains(&s_("2026-07-28")));
    assert!(get(get(r, "capabilities").unwrap(), "tools").is_some());
    assert!(str_of(r, "instructions").contains("instead of reasoning it out"));
    let info = get(get(r, "_meta").unwrap(), "io.modelcontextprotocol/serverInfo").unwrap();
    assert_eq!(str_of(info, "name"), "devfacts");
    assert_eq!(str_of(info, "version"), env!("CARGO_PKG_VERSION"));
    // no initialize: each request carries its protocol version
    let call = s.request(&format!(
        r#"{{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{{{meta},"name":"codeowners_lookup","arguments":{{"paths":["apps/web/a.ts"]}}}}}}"#
    ));
    let r = result(&call);
    assert_eq!(str_of(r, "resultType"), "complete");
    let first = &arr_of(get(r, "structuredContent").unwrap(), "results")[0];
    assert_eq!(arr_of(first, "owners"), [s_("@acme/web")]);
    let list = s.request(&format!(r#"{{"jsonrpc":"2.0","id":3,"method":"tools/list","params":{{{meta}}}}}"#));
    assert_eq!(arr_of(result(&list), "tools").len(), devfacts::server().tools().len());
    s.finish();
    let _ = std::fs::remove_dir_all(&root);
    println!("protocol: server/discover and stateless 2026-07-28 tools/list, tools/call over stdio");
}

fn s_(text: &str) -> Json {
    Json::String(text.to_string())
}
