//! The demo server as a real process (examples/demo.rs, built by `cargo test`):
//! stdout carries only MCP messages, a panic is logged to stderr and the
//! process keeps serving, and closing stdin ends it with status 0.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use mcpserve::json::{self, Json};

fn demo_binary() -> PathBuf {
    // `cargo test` builds examples into target/<profile>/examples/. The test
    // binary lives below target/<profile>/ too, at a depth that depends on the
    // Cargo version (deps/ in the classic layout, build/<pkg>/<hash>/deps/ in
    // the build-dir layout), so look upward from it.
    let exe = std::env::current_exe().unwrap();
    let name = format!("demo{}", std::env::consts::EXE_SUFFIX);
    exe.ancestors()
        .map(|dir| dir.join("examples").join(&name))
        .find(|path| path.is_file())
        .unwrap_or_else(|| {
            panic!("examples/{name} not found above {} (cargo test builds examples; run `cargo test -p mcpserve`)", exe.display())
        })
}

#[test]
fn stdio_process_end_to_end() {
    let mut child = Command::new(demo_binary())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn demo");
    let lines = [
        // modern, stateless
        r#"{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}}"#,
        // legacy session in the same process
        r#"{"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#,
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"boom"}}"#,
        r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"add","arguments":{"a":20,"b":22}}}"#,
        "this is not json",
        r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"},"name":"echo","arguments":{"text":"bye"}}}"#,
    ];
    let mut stdin = child.stdin.take().unwrap();
    for line in lines {
        stdin.write_all(line.as_bytes()).unwrap();
        stdin.write_all(b"\r\n").unwrap();
    }
    drop(stdin); // EOF: the server must exit by itself

    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        assert!(started.elapsed() < Duration::from_secs(10), "server did not exit after stdin closed");
        std::thread::sleep(Duration::from_millis(10));
    };
    let mut out = String::new();
    child.stdout.take().unwrap().read_to_string(&mut out).unwrap();
    let mut err = String::new();
    child.stderr.take().unwrap().read_to_string(&mut err).unwrap();

    assert!(status.success(), "exit status {status}; stderr: {err}");
    let replies: Vec<Json> =
        out.lines().map(|l| json::parse(l).unwrap_or_else(|e| panic!("stdout line is not JSON ({e}): {l}"))).collect();
    assert!(out.ends_with('\n') && !out.contains('\r'));
    let ids: Vec<String> = replies.iter().map(|r| json::get(r, "id").map(json::to_string).unwrap_or_default()).collect();
    assert_eq!(ids, ["1", "2", "3", "4", "5", "", "6"], "one reply per request, in order; none for the notification");
    let code = |r: &Json| json::get(r, "error").and_then(|e| json::get(e, "code")).and_then(json::as_i64);
    assert_eq!(code(&replies[3]), Some(-32603), "panic -> internal error");
    assert_eq!(code(&replies[5]), Some(-32700), "garbage line -> parse error");
    let sum = json::get(json::get(&replies[4], "result").unwrap(), "structuredContent").unwrap();
    assert_eq!(json::to_string(sum), r#"{"sum":42}"#, "the server kept serving after the panic");
    assert!(json::get(json::get(&replies[6], "result").unwrap(), "resultType").is_some());
    assert!(err.contains("boom requested"), "the panic is reported on stderr: {err:?}");
    println!("stdio: real process, 8 lines in, 7 replies, panic on stderr only, exit 0 on EOF");
}
