//! The patch tools through the real `devfacts` binary: `devfacts mcp` over
//! stdio (2026-07-28 stateless call and a legacy session), and
//! `devfacts call` with the default root taken from $CLAUDE_PROJECT_DIR.

mod patch_support;

use mcpserve::json::{self, Json};
use patch_support::*;
use std::io::{Read, Write};
use std::process::{Command, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_devfacts");
const BLOCK: &str = "    x = load()\n    y = x + 1\n    return y\n\n";

fn file() -> String {
    format!("def a():\n{BLOCK}def b():\n{BLOCK}")
}

#[test]
fn mcp_stdio_calls_patch_tools() {
    let d = Dir::new("stdio");
    d.write("m.py", &file());
    let plain = "--- a/m.py\n+++ b/m.py\n@@ -7,3 +7,3 @@\n     x = load()\n-    y = x + 1\n+    y = x + 2\n     return y\n";
    let root = d.path().display().to_string();
    let call_line = |id: u32, meta: bool, tool: &str, a: Json| {
        let mut params = vec![("name", json::s(tool)), ("arguments", a)];
        if meta {
            params.insert(
                0,
                (
                    "_meta",
                    json::obj(vec![(
                        "io.modelcontextprotocol/protocolVersion",
                        json::s("2026-07-28"),
                    )]),
                ),
            );
        }
        json::to_string(&json::obj(vec![
            ("jsonrpc", json::s("2.0")),
            ("id", json::n(id)),
            ("method", json::s("tools/call")),
            ("params", json::obj(params)),
        ]))
    };
    let new = file()
        .replacen("x + 1", "x + 2", 2)
        .replacen("x + 2", "x + 1", 1);
    let lines = vec![
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#.to_string(),
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#.to_string(),
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#.to_string(),
        call_line(3, false, "patch_apply", json::obj(vec![("root", json::s(root.clone())), ("patch", json::s(plain))])),
        call_line(4, true, "diff_unique", json::obj(vec![("root", json::s(root.clone())), ("path", json::s("m.py")), ("new_content", json::s(new.clone()))])),
    ];
    let mut child = Command::new(BIN)
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    for l in &lines {
        writeln!(stdin, "{l}").unwrap();
    }
    drop(stdin);
    let mut out = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut out)
        .unwrap();
    assert!(child.wait().unwrap().success());
    let replies: Vec<Json> = out.lines().map(|l| json::parse(l).unwrap()).collect();
    assert_eq!(replies.len(), 4, "{out}");
    let names: Vec<&str> = json::as_array(get(&replies[1], "result.tools"))
        .unwrap()
        .iter()
        .map(|t| str_at(t, "name"))
        .collect();
    assert!(
        names.contains(&"patch_apply") && names.contains(&"diff_unique"),
        "{names:?}"
    );
    // Refusal is a normal result (not isError): the model gets the candidates.
    let r3 = get(&replies[2], "result");
    assert!(
        !json::get(r3, "isError")
            .and_then(json::as_bool)
            .unwrap_or(false)
    );
    assert_eq!(
        ints(r3, "structuredContent.files.0.hunks.0.candidates"),
        [2, 7]
    );
    assert!(str_at(r3, "content.0.text").starts_with("Refused"));
    assert_eq!(d.read("m.py"), file());
    // diff_unique over the 2026-07-28 stateless path, then apply its diff via `devfacts call`.
    let r4 = get(&replies[3], "result");
    assert_eq!(str_at(r4, "resultType"), "complete");
    let diff = str_at(r4, "structuredContent.diff").to_string();
    assert!(bool_at(r4, "structuredContent.verified"));

    // `devfacts call` with root from $CLAUDE_PROJECT_DIR (run from elsewhere).
    let args = json::to_string(&json::obj(vec![("patch", json::s(diff))]));
    let o = Command::new(BIN)
        .args(["call", "patch_apply", &args])
        .env("CLAUDE_PROJECT_DIR", d.path())
        .current_dir(std::env::temp_dir())
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let res = json::parse(String::from_utf8(o.stdout).unwrap().trim()).unwrap();
    assert!(bool_at(&res, "written"));
    assert_eq!(str_at(&res, "root"), d.path().display().to_string());
    assert_eq!(d.read("m.py"), new);
    println!(
        "protocol: patch tools: devfacts mcp (legacy + 2026-07-28) refused the ambiguous patch, diff_unique's diff applied via devfacts call"
    );
}
