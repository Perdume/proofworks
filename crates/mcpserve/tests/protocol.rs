//! Conversations with the demo server over in-memory lines: both protocol
//! eras, JSON-RPC error handling, batches, notifications, schema-checked
//! arguments, and panic isolation.

mod common;

use common::*;
use mcpserve::json::{self, Json};
use mcpserve::{CallError, Server, Tool, ToolResult};

fn demo() -> Server {
    demo::server()
}

#[test]
fn modern_discover_list_call() {
    let mut s = demo();
    let discover = send(&mut s, &modern(1, "server/discover", ""));
    assert_eq!(
        json::to_string(&discover),
        concat!(
            r#"{"jsonrpc":"2.0","id":1,"result":{"resultType":"complete","#,
            r#""supportedVersions":["2026-07-28","2025-11-25","2025-06-18","2025-03-26","2024-11-05"],"#,
            r#""capabilities":{"tools":{}},"#,
            r#""instructions":"Demo tools for testing mcpserve. Call add instead of summing large integers yourself.","#,
            r#""ttlMs":3600000,"cacheScope":"public","#,
            r#""_meta":{"io.modelcontextprotocol/serverInfo":{"name":"mcpserve-demo","title":"mcpserve demo","version":"0.1.0"}}}}"#
        )
    );

    let list = send(&mut s, &modern(2, "tools/list", ""));
    let r = result(&list);
    assert_eq!(keys(r), ["_meta", "cacheScope", "resultType", "tools", "ttlMs"]);
    let names: Vec<&str> =
        json::as_array(json::get(r, "tools").unwrap()).unwrap().iter().map(|t| json::as_str(json::get(t, "name").unwrap()).unwrap()).collect();
    assert_eq!(names, ["add", "echo", "delete_note", "boom", "bad_output"], "registration order");
    let add = &json::as_array(json::get(r, "tools").unwrap()).unwrap()[0];
    assert_eq!(keys(add), ["annotations", "description", "inputSchema", "name", "outputSchema", "title"]);
    assert_eq!(
        json::to_string(json::get(add, "annotations").unwrap()),
        r#"{"title":"Add two integers","readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}"#
    );
    let delete = &json::as_array(json::get(r, "tools").unwrap()).unwrap()[2];
    assert_eq!(
        json::to_string(json::get(delete, "annotations").unwrap()),
        r#"{"title":"Delete a note","readOnlyHint":false,"destructiveHint":true,"idempotentHint":false,"openWorldHint":false}"#
    );

    let call = send(&mut s, &modern(3, "tools/call", r#""name":"add","arguments":{"a":9007199254740000,"b":992}"#));
    assert_eq!(
        json::to_string(&call),
        concat!(
            r#"{"jsonrpc":"2.0","id":3,"result":{"resultType":"complete","#,
            r#""content":[{"type":"text","text":"9007199254740000 + 992 = 9007199254740992"},{"type":"text","text":"{\"sum\":9007199254740992}"}],"#,
            r#""structuredContent":{"sum":9007199254740992},"isError":false,"#,
            r#""_meta":{"io.modelcontextprotocol/serverInfo":{"name":"mcpserve-demo","title":"mcpserve demo","version":"0.1.0"}}}}"#
        )
    );
    println!("scenario: modern discover -> list -> call");
}

#[test]
fn legacy_handshake_list_call() {
    let mut s = demo();
    let init = send(&mut s, &request(1, "initialize", r#"{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"c","version":"1"}}"#));
    assert_eq!(
        json::to_string(&init),
        concat!(
            r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"#,
            r#""serverInfo":{"name":"mcpserve-demo","title":"mcpserve demo","version":"0.1.0"},"#,
            r#""instructions":"Demo tools for testing mcpserve. Call add instead of summing large integers yourself."}}"#
        )
    );
    assert_eq!(s.handle(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#), None);
    let list = send(&mut s, &request(2, "tools/list", ""));
    assert_eq!(keys(result(&list)), ["tools"], "no resultType/ttlMs before 2026-07-28");
    let call = send(&mut s, &request(3, "tools/call", r#"{"name":"echo","arguments":{"text":"hi","times":2}}"#));
    assert_eq!(json::to_string(&call), r#"{"jsonrpc":"2.0","id":3,"result":{"content":[{"type":"text","text":"hi hi"}],"isError":false}}"#);
    let ping = send(&mut s, &request(4, "ping", ""));
    assert_eq!(json::to_string(&ping), r#"{"jsonrpc":"2.0","id":4,"result":{}}"#);
    println!("scenario: legacy initialize -> initialized -> list -> call -> ping");
}

#[test]
fn legacy_shapes_follow_the_negotiated_version() {
    // (requested, answered, tool keys, call keys)
    let table: &[(&str, &str, &[&str], &[&str])] = &[
        ("2024-11-05", "2024-11-05", &["description", "inputSchema", "name"], &["content", "isError"]),
        ("2025-03-26", "2025-03-26", &["annotations", "description", "inputSchema", "name"], &["content", "isError"]),
        (
            "2025-06-18",
            "2025-06-18",
            &["annotations", "description", "inputSchema", "name", "outputSchema", "title"],
            &["content", "isError", "structuredContent"],
        ),
        (
            "2025-11-25",
            "2025-11-25",
            &["annotations", "description", "inputSchema", "name", "outputSchema", "title"],
            &["content", "isError", "structuredContent"],
        ),
        // Unknown or modern versions in initialize get the newest legacy version.
        ("2026-07-28", "2025-11-25", &["annotations", "description", "inputSchema", "name", "outputSchema", "title"], &[
            "content",
            "isError",
            "structuredContent",
        ]),
        ("1999-01-01", "2025-11-25", &["annotations", "description", "inputSchema", "name", "outputSchema", "title"], &[
            "content",
            "isError",
            "structuredContent",
        ]),
    ];
    for (asked, answered, tool_keys, call_keys) in table {
        let mut s = demo();
        let init = send(&mut s, &request(1, "initialize", &format!(r#"{{"protocolVersion":"{asked}","capabilities":{{}}}}"#)));
        assert_eq!(json::as_str(json::get(result(&init), "protocolVersion").unwrap()), Some(*answered), "{asked}");
        let info = json::get(result(&init), "serverInfo").unwrap();
        assert_eq!(json::get(info, "title").is_some(), *answered >= "2025-06-18", "{asked}: serverInfo.title");
        let list = send(&mut s, &request(2, "tools/list", "{}"));
        let add = &json::as_array(json::get(result(&list), "tools").unwrap()).unwrap()[0];
        assert_eq!(keys(add), *tool_keys, "{asked}");
        let call = send(&mut s, &request(3, "tools/call", r#"{"name":"add","arguments":{"a":1,"b":2}}"#));
        assert_eq!(keys(result(&call)), *call_keys, "{asked}");
    }
    println!("scenario: legacy result shapes for 4 versions + 2 fallbacks");
}

#[test]
fn modern_and_legacy_requests_mix_on_one_process() {
    let mut s = demo();
    send(&mut s, &request(1, "initialize", r#"{"protocolVersion":"2024-11-05"}"#));
    let modern_list = send(&mut s, &modern(2, "tools/list", ""));
    assert!(json::get(result(&modern_list), "resultType").is_some());
    let legacy_list = send(&mut s, &request(3, "tools/list", ""));
    let add = &json::as_array(json::get(result(&legacy_list), "tools").unwrap()).unwrap()[0];
    assert_eq!(keys(add), ["description", "inputSchema", "name"], "the 2024-11-05 session is unaffected");
    // A legacy version named in _meta gets that version's shapes, statelessly.
    let meta_legacy = send(
        &mut s,
        &request(4, "tools/call", r#"{"_meta":{"io.modelcontextprotocol/protocolVersion":"2025-03-26"},"name":"add","arguments":{"a":1,"b":1}}"#),
    );
    assert_eq!(keys(result(&meta_legacy)), ["content", "isError"]);
}

#[test]
fn unsupported_protocol_version() {
    let mut s = demo();
    let line = r#"{"jsonrpc":"2.0","id":"x","method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2099-01-01"}}}"#;
    assert_eq!(
        json::to_string(&send(&mut s, line)),
        concat!(
            r#"{"jsonrpc":"2.0","id":"x","error":{"code":-32022,"message":"Unsupported protocol version","#,
            r#""data":{"supported":["2026-07-28","2025-11-25","2025-06-18","2025-03-26","2024-11-05"],"requested":"2099-01-01"}}}"#
        )
    );
    // Discover is answered even without _meta; with a bad version it is refused too.
    let line = r#"{"jsonrpc":"2.0","id":2,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-01-01"}}}"#;
    assert_eq!(code(&send(&mut s, line)), -32022);
    let line = r#"{"jsonrpc":"2.0","id":3,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":20260728}}}"#;
    assert_eq!(code(&send(&mut s, line)), -32602);
    let discover = send(&mut s, r#"{"jsonrpc":"2.0","id":4,"method":"server/discover"}"#);
    assert_eq!(json::as_str(json::get(result(&discover), "resultType").unwrap()), Some("complete"));
    println!("scenario: unsupported version -32022");
}

#[test]
fn json_rpc_errors() {
    let mut s = demo();
    let cases: &[(&str, &str)] = &[
        ("{", r#"{"jsonrpc":"2.0","error":{"code":-32700,"message":"Parse error: Invalid JSON"}}"#),
        (r#"{"a":1} x"#, r#"{"jsonrpc":"2.0","error":{"code":-32700,"message":"Parse error: Invalid JSON"}}"#),
        ("\"just a string\"", r#"{"jsonrpc":"2.0","error":{"code":-32600,"message":"Invalid Request: a message must be a JSON object"}}"#),
        (r#"{"id":1,"method":"ping"}"#, r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32600,"message":"Invalid Request: \"jsonrpc\" must be \"2.0\""}}"#),
        (r#"{"jsonrpc":"1.0","id":1,"method":"ping"}"#, r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32600,"message":"Invalid Request: \"jsonrpc\" must be \"2.0\""}}"#),
        (r#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#, r#"{"jsonrpc":"2.0","error":{"code":-32600,"message":"Invalid Request: \"id\" must be a string or a number"}}"#),
        (r#"{"jsonrpc":"2.0","id":[1],"method":"ping"}"#, r#"{"jsonrpc":"2.0","error":{"code":-32600,"message":"Invalid Request: \"id\" must be a string or a number"}}"#),
        (r#"{"jsonrpc":"2.0","id":7}"#, r#"{"jsonrpc":"2.0","id":7,"error":{"code":-32600,"message":"Invalid Request: \"method\" must be a string"}}"#),
        (r#"{"jsonrpc":"2.0","id":7,"method":5}"#, r#"{"jsonrpc":"2.0","id":7,"error":{"code":-32600,"message":"Invalid Request: \"method\" must be a string"}}"#),
        (r#"{"jsonrpc":"2.0","id":8,"method":"resources/list"}"#, r#"{"jsonrpc":"2.0","id":8,"error":{"code":-32601,"message":"Method not found: resources/list"}}"#),
        (r#"{"jsonrpc":"2.0","id":9,"method":"tools/list","params":[1]}"#, r#"{"jsonrpc":"2.0","id":9,"error":{"code":-32602,"message":"Invalid params for tools/list: 'params' must be an object"}}"#),
        (r#"{"jsonrpc":"2.0","id":10,"method":"tools/list","params":{"cursor":"abc"}}"#, r#"{"jsonrpc":"2.0","id":10,"error":{"code":-32602,"message":"Invalid params for tools/list: unknown cursor (every tool is returned on the first page)"}}"#),
        (r#"{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{}}"#, r#"{"jsonrpc":"2.0","id":11,"error":{"code":-32602,"message":"Invalid params for tools/call: 'name' is required"}}"#),
        (r#"{"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":3}}"#, r#"{"jsonrpc":"2.0","id":12,"error":{"code":-32602,"message":"Invalid params for tools/call: 'name' must be a string"}}"#),
        (r#"{"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"add","arguments":"a=1"}}"#, r#"{"jsonrpc":"2.0","id":13,"error":{"code":-32602,"message":"Invalid params for tools/call: 'arguments' must be an object"}}"#),
        (r#"{"jsonrpc":"2.0","id":14,"method":"tools/call","params":{"name":"nope"}}"#, r#"{"jsonrpc":"2.0","id":14,"error":{"code":-32602,"message":"Unknown tool: nope","data":{"available":["add","echo","delete_note","boom","bad_output"]}}}"#),
        // JSON, with a value no `Json` holds: the request is refused by its id, or its sender would wait for the answer.
        (r#"{"jsonrpc":"2.0","id":15,"method":"tools/call","params":{"name":"echo","arguments":{"text":"caf\udce9.txt"}}}"#, r#"{"jsonrpc":"2.0","id":15,"error":{"code":-32600,"message":"Invalid Request: a string holds a \\u escape for half of a surrogate pair, which is not Unicode text"}}"#),
        (r#"{"params":{"name":"echo","arguments":{"\uD83D\u0041":"\ud83d\ude00\\ud800"}},"method":"tools/call","id":"a","jsonrpc":"2.0"}"#, r#"{"jsonrpc":"2.0","id":"a","error":{"code":-32600,"message":"Invalid Request: a string holds a \\u escape for half of a surrogate pair, which is not Unicode text"}}"#),
        (r#"{"jsonrpc":"2.0","id":16,"method":"tools/call","params":{"name":"add","arguments":{"a":-1e999,"b":"1e999"}}}"#, r#"{"jsonrpc":"2.0","id":16,"error":{"code":-32600,"message":"Invalid Request: a number is beyond the range of a 64-bit float"}}"#),
        // An id that cannot be given back, and a line that is not JSON for another reason as well.
        (r#"{"jsonrpc":"2.0","id":"\ud800","method":"ping"}"#, r#"{"jsonrpc":"2.0","error":{"code":-32600,"message":"Invalid Request: a string holds a \\u escape for half of a surrogate pair, which is not Unicode text"}}"#),
        (r#"{"jsonrpc":"2.0","id":1e999,"method":"ping"}"#, r#"{"jsonrpc":"2.0","error":{"code":-32600,"message":"Invalid Request: a number is beyond the range of a 64-bit float"}}"#),
        (r#"{"jsonrpc":"2.0","id":17,"method":"ping","params":{"x":"\ud800"}"#, r#"{"jsonrpc":"2.0","error":{"code":-32700,"message":"Parse error: Invalid JSON"}}"#),
        (r#"{"jsonrpc":"2.0","id":18,"method":"ping","params":{"x":01e999}}"#, r#"{"jsonrpc":"2.0","error":{"code":-32700,"message":"Parse error: Invalid JSON"}}"#),
        // Every request of a batch is refused; what needs no answer gets none.
        (r#"[{"jsonrpc":"2.0","id":19,"method":"ping"},{"jsonrpc":"2.0","method":"notifications/x","params":{"r":"\ud800"}},{"jsonrpc":"2.0","id":20,"method":"ping"}]"#, r#"[{"jsonrpc":"2.0","id":19,"error":{"code":-32600,"message":"Invalid Request: a string holds a \\u escape for half of a surrogate pair, which is not Unicode text"}},{"jsonrpc":"2.0","id":20,"error":{"code":-32600,"message":"Invalid Request: a string holds a \\u escape for half of a surrogate pair, which is not Unicode text"}}]"#),
    ];
    for (line, want) in cases {
        let got = s.handle(line).unwrap_or_else(|| panic!("no reply to {line}"));
        assert_eq!(&got, want, "input {line}");
    }
    let deep = "[".repeat(10_000);
    assert_eq!(code(&send(&mut s, &deep)), -32700);
    assert!(message(&send(&mut s, &deep)).contains("deeper than 128"));
    println!("scenario: JSON-RPC error table {} cases + depth bomb", cases.len());
}

#[test]
fn notifications_responses_and_blank_lines_get_no_reply() {
    let mut s = demo();
    for line in [
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1,"reason":"x"}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/progress","params":{"progressToken":1,"progress":1}}"#,
        r#"{"jsonrpc":"2.0","method":"tools/call","params":{"name":"boom"}}"#, // a notification is never answered, even a bad one
        r#"{"jsonrpc":"2.0","method":"no/such/notification"}"#,
        r#"{"jsonrpc":"2.0","id":5,"result":{}}"#,
        r#"{"jsonrpc":"2.0","id":6,"error":{"code":1,"message":"m"}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1,"reason":"\ud83d"}}"#,
        r#"{"jsonrpc":"2.0","id":5,"result":{"x":1e999}}"#,
        "",
        "\n",
        "  \r\n",
    ] {
        assert_eq!(s.handle(line), None, "{line:?}");
    }
    // Line terminators and a byte-order mark are tolerated.
    assert!(s.handle("{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\r\n").is_some());
    assert!(s.handle("\u{feff}{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}").is_some());
    println!("scenario: notifications, client responses, blank lines -> silence");
}

#[test]
fn batches() {
    let mut s = demo();
    let reply = s
        .handle(concat!(
            r#"[{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}},"#,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"},"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"echo","arguments":{"text":"x"}}},"#,
            r#"5,"#,
            r#"{"jsonrpc":"2.0","id":3,"method":"nope"}]"#
        ))
        .unwrap();
    let items = json::parse(&reply).unwrap();
    let items = json::as_array(&items).unwrap();
    assert_eq!(items.len(), 4, "the notification gets no entry: {reply}");
    assert_eq!(json::as_str(json::get(result(&items[0]), "protocolVersion").unwrap()), Some("2025-03-26"));
    assert_eq!(json::to_string(&items[1]), r#"{"jsonrpc":"2.0","id":2,"result":{"content":[{"type":"text","text":"x"}],"isError":false}}"#);
    assert_eq!(code(&items[2]), -32600);
    assert_eq!(code(&items[3]), -32601);
    assert_eq!(s.handle("[]").unwrap(), r#"{"jsonrpc":"2.0","error":{"code":-32600,"message":"Invalid Request: empty batch"}}"#);
    assert_eq!(s.handle(r#"[{"jsonrpc":"2.0","method":"notifications/initialized"}]"#), None);
    println!("scenario: batches");
}

#[test]
fn arguments_are_checked_against_the_input_schema() {
    let mut s = demo();
    let cases: &[(&str, &str)] = &[
        (r#""name":"add","arguments":{"a":1}"#, r#"Invalid arguments for tool add: $: missing required property "b""#),
        (r#""name":"add","arguments":{"a":1,"b":"2"}"#, r#"Invalid arguments for tool add: $.b: expected integer, got string "2""#),
        (r#""name":"add","arguments":{"a":1.5,"b":2,"c":3}"#, r#"Invalid arguments for tool add: $: unknown property "c" (allowed: "a", "b"); $.a: expected integer, got number 1.5"#),
        (r#""name":"add""#, r#"Invalid arguments for tool add: $: missing required property "a"; $: missing required property "b""#),
        (r#""name":"echo","arguments":{"text":""}"#, "Invalid arguments for tool echo: $.text: string has 0 characters, fewer than minLength 1"),
        (r#""name":"echo","arguments":{"text":"x","times":9}"#, "Invalid arguments for tool echo: $.times: 9 is greater than the maximum 5"),
    ];
    for (params, want) in cases {
        let reply = send(&mut s, &modern(1, "tools/call", params));
        let r = result(&reply);
        assert_eq!(json::get(r, "isError"), Some(&Json::Bool(true)), "{params}");
        assert!(json::get(r, "structuredContent").is_none(), "errors carry no structured content");
        let text = json::get(&json::as_array(json::get(r, "content").unwrap()).unwrap()[0], "text").unwrap();
        assert_eq!(json::as_str(text), Some(*want), "{params}");
    }
    // A handler's own error result.
    let reply = send(&mut s, &modern(2, "tools/call", r#""name":"delete_note","arguments":{"id":"n1"}"#));
    assert_eq!(json::get(result(&reply), "isError"), Some(&Json::Bool(true)));
    println!("scenario: input schema violations -> isError ({} cases)", cases.len());
}

#[test]
fn a_panicking_handler_does_not_take_the_server_down() {
    let mut s = demo();
    for round in 0..3 {
        let reply = send(&mut s, &modern(round, "tools/call", r#""name":"boom""#));
        assert_eq!(code(&reply), -32603);
        assert_eq!(message(&reply), "Internal error: tool boom panicked: boom requested");
        let ok = send(&mut s, &modern(100 + round, "tools/call", r#""name":"add","arguments":{"a":1,"b":1}"#));
        assert_eq!(json::get(result(&ok), "isError"), Some(&Json::Bool(false)));
    }
    let reply = send(&mut s, &modern(9, "tools/call", r#""name":"bad_output""#));
    assert_eq!(code(&reply), -32603);
    assert!(
        message(&reply).starts_with(
            r#"Internal error: tool bad_output returned structured content that does not match its outputSchema: $.sum: expected integer"#
        ),
        "{}",
        message(&reply)
    );
    println!("scenario: panic isolation (3 rounds) + output schema guard");
}

#[test]
fn call_without_json_rpc() {
    let s = demo();
    let ok = s.call("add", &j(r#"{"a":40,"b":2}"#)).unwrap();
    assert_eq!(ok, ToolResult::ok("40 + 2 = 42", j(r#"{"sum":42}"#)));
    let bad = s.call("add", &j(r#"{"a":40}"#)).unwrap();
    assert!(bad.is_error && bad.summary.starts_with("Invalid arguments for tool add:"));
    let not_object = s.call("add", &j("[1,2]")).unwrap();
    assert_eq!(not_object.summary, "Invalid arguments for tool add: $: expected object, got array of 2 items");
    assert_eq!(s.call("nope", &j("{}")), Err(CallError::UnknownTool("nope".into())));
    assert_eq!(CallError::UnknownTool("nope".into()).to_string(), "unknown tool: nope");
    let panicked = s.call("boom", &j("{}")).unwrap();
    assert!(panicked.is_error && panicked.summary == "internal error: tool boom panicked: boom requested");
    assert_eq!(s.tools().len(), 5);
    let defs = s.tool_definitions();
    assert_eq!(json::as_array(&defs).unwrap().len(), 5);
    assert!(json::get(&json::as_array(&defs).unwrap()[0], "outputSchema").is_some());
}

#[test]
fn serve_over_buffers() {
    let mut s = demo().max_message_bytes(200);
    let mut input = Vec::new();
    input.extend_from_slice(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-11-25\"}}\r\n");
    input.extend_from_slice(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n");
    input.extend_from_slice(b"\n");
    input.extend_from_slice(b"{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\",\"params\":{\"x\":\"\xff\"}}\n"); // not UTF-8
    input.extend_from_slice(format!("{{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"ping\",\"params\":{{\"pad\":\"{}\"}}}}\n", "x".repeat(300)).as_bytes());
    input.extend_from_slice(b"{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{\"name\":\"boom\"}}\n");
    input.extend_from_slice(b"{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"ping\"}"); // no final newline
    let mut output = Vec::new();
    s.serve(&input[..], &mut output).unwrap();
    let text = String::from_utf8(output).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert!(text.ends_with('\n'));
    assert_eq!(lines.len(), 5, "{text}");
    assert_eq!(code(&j(lines[1])), -32700);
    assert_eq!(message(&j(lines[1])), "Parse error: message is not valid UTF-8");
    assert_eq!(lines[2], r#"{"jsonrpc":"2.0","error":{"code":-32600,"message":"Invalid Request: message exceeds 200 bytes"}}"#);
    assert_eq!(code(&j(lines[3])), -32603);
    assert_eq!(lines[4], r#"{"jsonrpc":"2.0","id":5,"result":{}}"#);
    println!("scenario: serve() over buffers (CRLF, blank, bad UTF-8, oversize, panic, no final newline)");
}

#[test]
fn serve_stops_quietly_when_the_client_stops_reading() {
    struct Closed;
    impl std::io::Write for Closed {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut s = demo();
    let input = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n";
    assert!(s.serve(&input[..], Closed).is_ok());
}

// ---------------------------------------------------------------------------
// Programming errors are caught when the server is built.
// ---------------------------------------------------------------------------

fn panics(f: impl FnOnce() + std::panic::UnwindSafe) -> String {
    let err = std::panic::catch_unwind(f).expect_err("expected a panic");
    err.downcast_ref::<String>().cloned().or_else(|| err.downcast_ref::<&str>().map(|s| s.to_string())).unwrap()
}

fn noop(_: &Json) -> ToolResult {
    ToolResult::text("")
}

#[test]
fn tool_definition_mistakes_panic_at_build_time() {
    let ok = r#"{"type":"object","additionalProperties":false}"#;
    let cases: Vec<(String, &str)> = vec![
        (panics(|| drop(Tool::new("", "t", "d", ok, noop))), "tool name \"\" must be 1 to 128 characters"),
        (panics(|| drop(Tool::new("has space", "t", "d", ok, noop))), "tool name \"has space\""),
        (panics(|| drop(Tool::new(&"x".repeat(129), "t", "d", ok, noop))), "must be 1 to 128 characters"),
        (panics(|| drop(Tool::new("t", "t", "d", "{", noop))), "tool t: input schema is not JSON"),
        (panics(|| drop(Tool::new("t", "t", "d", r#"{"type":"object","additionalProperties":false,"properties":{"x":{"type":"string","format":"uri"}}}"#, noop))), "tool t: input schema: #/properties/x: unsupported keyword \"format\""),
        (panics(|| drop(Tool::new("t", "t", "d", r#"{"type":"array","additionalProperties":false}"#, noop))), "input schema root must be {\"type\": \"object\", ...}"),
        (panics(|| drop(Tool::new("t", "t", "d", r#"{"type":"object"}"#, noop))), "input schema root must set \"additionalProperties\": false"),
        (panics(|| drop(Tool::new("t", "t", "d", ok, noop).output_schema(r#"{"type":"string"}"#))), "tool t: output schema root must be"),
        (panics(|| drop(Server::new("s", "1").tool(Tool::new("t", "t", "d", ok, noop)).tool(Tool::new("t", "t", "d", ok, noop)))), "tool t is registered twice"),
    ];
    for (got, want) in &cases {
        assert!(got.contains(want), "want {want:?} in {got:?}");
    }
    // Names may use the full allowed alphabet.
    drop(Tool::new("a-Z_0.9", "t", "d", ok, noop));
    println!("scenario: {} build-time panics", cases.len());
}

#[test]
fn annotation_builders() {
    let ok = r#"{"type":"object","additionalProperties":false}"#;
    let t = Tool::new("t", "T", "d", ok, noop);
    assert_eq!(t.annotations, mcpserve::Annotations::default());
    let t = t.destructive().idempotent().open_world();
    assert!(t.annotations.destructive && t.annotations.idempotent && t.annotations.open_world && !t.annotations.read_only);
    let t = t.read_only();
    assert!(t.annotations.read_only && !t.annotations.destructive);
    assert!(format!("{t:?}").contains("name: \"t\""));
    let s = Server::new("n", "1").title("T").ttl_ms(5).tool(t);
    let discover = mcpserve::json::parse(&Server::new("n", "1").ttl_ms(5).handle(r#"{"jsonrpc":"2.0","id":1,"method":"server/discover"}"#).unwrap()).unwrap();
    assert_eq!(json::as_u64(json::get(result(&discover), "ttlMs").unwrap()), Some(5));
    assert!(format!("{s:?}").contains("tools: [\"t\"]"));
}
