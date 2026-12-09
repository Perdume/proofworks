//! Responses checked against the official MCP schemas of every revision the
//! server speaks (tests/spec/schema-<rev>.json, strict mode: no member the
//! revision does not define), and against the official 2026-07-28 example
//! messages (tests/spec/examples/).

mod common;

use common::specschema::Spec;
use common::*;
use mcpserve::json::{self, Json};
use mcpserve::{Server, Tool, ToolResult};

const LEGACY: [&str; 4] = ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"];

/// Name of the error-response definition in a revision's schema.
fn error_def(spec: &Spec) -> &'static str {
    if spec.has("JSONRPCErrorResponse") { "JSONRPCErrorResponse" } else { "JSONRPCError" }
}

/// Check the success envelope by hand (older schemas type `result` loosely),
/// then the result against `def`.
fn assert_result(spec: &Spec, def: &str, reply: &Json) {
    assert_eq!(keys(reply), ["id", "jsonrpc", "result"], "{}", json::to_string(reply));
    spec.assert(def, result(reply), true);
}

#[test]
fn legacy_responses_match_each_revisions_schema() {
    let mut checked = 0;
    for rev in LEGACY {
        let spec = Spec::load(rev);
        let mut s = demo::server();
        let init = send(&mut s, &request(1, "initialize", &format!(r#"{{"protocolVersion":"{rev}","capabilities":{{}},"clientInfo":{{"name":"t","version":"1"}}}}"#)));
        assert_result(&spec, "InitializeResult", &init);
        assert_result(&spec, "ListToolsResult", &send(&mut s, &request(2, "tools/list", "")));
        for (id, params) in [
            (3, r#"{"name":"add","arguments":{"a":1,"b":2}}"#),     // structured
            (4, r#"{"name":"echo","arguments":{"text":"x"}}"#),     // text only
            (5, r#"{"name":"add","arguments":{"a":"1","b":2}}"#),   // schema violation -> isError
            (6, r#"{"name":"delete_note","arguments":{"id":"n"}}"#), // handler error
        ] {
            assert_result(&spec, "CallToolResult", &send(&mut s, &request(id, "tools/call", params)));
        }
        if spec.has("EmptyResult") {
            assert_result(&spec, "EmptyResult", &send(&mut s, &request(7, "ping", "")));
        }
        for line in [
            request(8, "tools/call", r#"{"name":"nope"}"#),
            request(9, "tools/call", r#"{"name":"boom"}"#),
            request(10, "no/such/method", ""),
        ] {
            spec.assert(error_def(&spec), &send(&mut s, &line), true);
        }
        checked += 1;
    }
    println!("spec: legacy responses valid under {checked} official schemas (strict)");
}

#[test]
fn modern_responses_match_the_2026_07_28_schema() {
    let spec = Spec::load("2026-07-28");
    let mut s = demo::server();
    spec.assert("DiscoverResultResponse", &send(&mut s, &modern(1, "server/discover", "")), true);
    spec.assert("DiscoverResultResponse", &send(&mut s, r#"{"jsonrpc":"2.0","id":"d","method":"server/discover"}"#), true);
    spec.assert("ListToolsResultResponse", &send(&mut s, &modern(2, "tools/list", "")), true);
    for (id, extra) in [
        (3, r#""name":"add","arguments":{"a":1,"b":2}"#),
        (4, r#""name":"echo","arguments":{"text":"x","times":3}"#),
        (5, r#""name":"add","arguments":{}"#),
        (6, r#""name":"delete_note","arguments":{"id":"n"}"#),
    ] {
        spec.assert("CallToolResultResponse", &send(&mut s, &modern(id, "tools/call", extra)), true);
    }
    let unsupported = send(&mut s, r#"{"jsonrpc":"2.0","id":7,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"1900-01-01"}}}"#);
    spec.assert("UnsupportedProtocolVersionError", &unsupported, true);
    for line in [
        "{not json".to_string(),
        "[]".to_string(),
        r#"{"jsonrpc":"2.0","id":true,"method":"ping"}"#.to_string(),
        modern(8, "tools/call", r#""name":"nope""#),
        modern(9, "tools/call", r#""name":"boom""#),
        modern(10, "tools/call", r#""name":"add","arguments":7"#),
        modern(11, "resources/list", ""),
    ] {
        spec.assert("JSONRPCErrorResponse", &send(&mut s, &line), true);
    }
    println!("spec: modern responses valid under the 2026-07-28 schema (strict)");
}

#[test]
fn strict_mode_catches_fields_a_revision_does_not_define() {
    // The guard behind the legacy test: these would slip through a plain check.
    let old = Spec::load("2025-03-26");
    let with_structured = j(r#"{"content":[{"type":"text","text":"x"}],"isError":false,"structuredContent":{"a":1}}"#);
    assert!(old.check("CallToolResult", &with_structured, false).is_ok());
    assert!(old.check("CallToolResult", &with_structured, true).is_err());
    let titled_tool = j(r#"{"name":"t","title":"T","inputSchema":{"type":"object"}}"#);
    assert!(Spec::load("2024-11-05").check("Tool", &titled_tool, true).is_err());
    assert!(Spec::load("2025-06-18").check("Tool", &titled_tool, true).is_ok());
    let modern = Spec::load("2026-07-28");
    assert!(modern.check("CallToolResult", &j(r#"{"content":[]}"#), true).is_err(), "resultType is required in 2026-07-28");
}

// ---------------------------------------------------------------------------
// Official example messages (schema/2026-07-28/examples)
// ---------------------------------------------------------------------------

fn example(name: &str) -> Json {
    let path = format!("{}/tests/spec/examples/{name}.json", env!("CARGO_MANIFEST_DIR"));
    j(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}")))
}

#[test]
fn official_examples_pass_the_test_validator() {
    // Sanity of the validator itself: the spec's own examples are valid.
    let spec = Spec::load("2026-07-28");
    let table = [
        ("DiscoverResult__server-capabilities-discovery", "DiscoverResult"),
        ("DiscoverResultResponse__discover-result-response", "DiscoverResultResponse"),
        ("ListToolsResult__tools-list-with-cursor-and-ttl", "ListToolsResult"),
        ("ListToolsResultResponse__list-tools-result-response", "ListToolsResultResponse"),
        ("CallToolResult__result-with-structured-content", "CallToolResult"),
        ("CallToolResult__result-with-unstructured-text", "CallToolResult"),
        ("CallToolResult__invalid-tool-input-error", "CallToolResult"),
        ("CallToolResult__missing-required-argument-error", "CallToolResult"),
        ("CallToolResultResponse__call-tool-result-response", "CallToolResultResponse"),
        ("UnsupportedProtocolVersionError__unsupported-version", "UnsupportedProtocolVersionError"),
        ("Tool__with-output-schema-for-structured-content", "Tool"),
        ("Tool__with-no-parameters", "Tool"),
    ];
    for (file, def) in table {
        spec.assert(def, &example(file), false);
        // And a broken copy fails: drop a required member.
        let broken = without(&example(file), &[match def {
            "Tool" => "name",
            "UnsupportedProtocolVersionError" => "error",
            d if d.ends_with("Response") => "result",
            _ => "resultType",
        }]);
        assert!(spec.check(def, &broken, false).is_err(), "{file}: validator accepted a broken copy");
    }
    println!("spec: {} official examples valid, broken copies rejected", table.len());
}

/// The example server: `get_weather` as in the spec's examples.
fn example_server() -> Server {
    Server::new("ExampleServer", "1.0.0").tool(
        Tool::new(
            "get_weather",
            "Weather Information Provider",
            "Get current weather information for a location",
            r#"{"type":"object","properties":{"location":{"type":"string","description":"City name or zip code"}},
                "required":["location"],"additionalProperties":false}"#,
            |_| ToolResult::text("Current weather in New York:\nTemperature: 72°F\nConditions: Partly cloudy"),
        )
        .read_only(),
    )
}

fn line(value: &Json) -> String {
    json::to_string(value)
}

#[test]
fn official_requests_get_the_official_responses() {
    let mut s = example_server();
    let server_info = j(r#"{"io.modelcontextprotocol/serverInfo":{"name":"ExampleServer","version":"1.0.0"}}"#);

    // server/discover: identical except that we list every version we speak and
    // serve no resources.
    let ours = send(&mut s, &line(&example("DiscoverRequest__server-discover-request")));
    let theirs = example("DiscoverResultResponse__discover-result-response");
    let ours_versions = json::as_array(json::get(result(&ours), "supportedVersions").unwrap()).unwrap().to_vec();
    for v in json::as_array(json::get(result(&theirs), "supportedVersions").unwrap()).unwrap() {
        assert!(ours_versions.contains(v), "missing {}", json::to_string(v));
    }
    let theirs = without(&theirs, &["result", "capabilities", "resources"]);
    let ours = with(&ours, &["result", "supportedVersions"], json::get(result(&theirs), "supportedVersions").unwrap().clone());
    assert!(json::equal(&ours, &theirs), "discover\nours   {}\ntheirs {}", line(&ours), line(&theirs));

    // tools/list: identical except the example's icon and next-page cursor, our
    // annotations, and the additionalProperties: false we require.
    let ours = send(&mut s, &line(&example("ListToolsRequest__list-tools-request")));
    let theirs = example("ListToolsResultResponse__list-tools-result-response");
    let theirs = without(&without(&theirs, &["result", "nextCursor"]), &["result", "tools"]);
    let their_tool = without(&json::as_array(json::get(result(&example("ListToolsResultResponse__list-tools-result-response")), "tools").unwrap()).unwrap()[0], &["icons"]);
    let theirs = with(&with(&theirs, &["result", "tools"], json::arr(vec![their_tool])), &["result", "_meta"], server_info.clone());
    let our_tool = &json::as_array(json::get(result(&ours), "tools").unwrap()).unwrap()[0];
    let our_tool = without(&without(our_tool, &["annotations"]), &["inputSchema", "additionalProperties"]);
    let ours = with(&ours, &["result", "tools"], json::arr(vec![our_tool]));
    assert!(json::equal(&ours, &theirs), "tools/list\nours   {}\ntheirs {}", line(&ours), line(&theirs));

    // tools/call: identical except our serverInfo.
    let ours = send(&mut s, &line(&example("CallToolRequest__call-tool-request")));
    let theirs = with(&example("CallToolResultResponse__call-tool-result-response"), &["result", "_meta"], server_info.clone());
    assert!(json::equal(&ours, &theirs), "tools/call\nours   {}\ntheirs {}", line(&ours), line(&theirs));

    // Errors: same code and message.
    let unknown = send(&mut s, &modern(1, "tools/call", r#""name":"invalid_tool_name""#));
    assert!(json::equal(&without(error(&unknown), &["data"]), &example("InvalidParamsError__unknown-tool")));
    let malformed = send(&mut s, &modern(2, "tools/call", r#""name":"get_weather","arguments":"New York""#));
    assert!(json::equal(error(&malformed), &example("InvalidParamsError__malformed-tool-call")));
    let parse = send(&mut s, "{\"jsonrpc\":");
    assert!(json::equal(error(&parse), &example("ParseError__invalid-json")));
    let unsupported = send(&mut s, r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"1900-01-01"}}}"#);
    let theirs = example("UnsupportedProtocolVersionError__unsupported-version");
    let ours = with(&unsupported, &["error", "data", "supported"], json::get(json::get(error(&theirs), "data").unwrap(), "supported").unwrap().clone());
    assert!(json::equal(&ours, &theirs), "-32022\nours   {}\ntheirs {}", line(&ours), line(&theirs));

    // Invalid arguments: same opening words as the spec's example text.
    let missing = send(&mut s, &modern(3, "tools/call", r#""name":"get_weather","arguments":{}"#));
    let text = json::as_str(json::get(&json::as_array(json::get(result(&missing), "content").unwrap()).unwrap()[0], "text").unwrap()).unwrap();
    assert_eq!(text, r#"Invalid arguments for tool get_weather: $: missing required property "location""#);
    assert!(
        json::as_str(json::get(&json::as_array(json::get(&example("CallToolResult__missing-required-argument-error"), "content").unwrap()).unwrap()[0], "text").unwrap())
            .unwrap()
            .starts_with("Invalid arguments for tool calculate: ")
    );
    println!("spec: official requests -> official responses (discover, tools/list, tools/call, 4 errors)");
}
