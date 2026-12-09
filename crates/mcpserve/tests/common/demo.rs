//! The demo server used by the tests, `examples/demo.rs` and the SDK interop
//! harness (`make verify-full`). One tool per behaviour worth testing.

use mcpserve::json::{self, obj};
use mcpserve::{Server, Tool, ToolResult};

pub fn server() -> Server {
    Server::new("mcpserve-demo", "0.1.0")
        .title("mcpserve demo")
        .instructions("Demo tools for testing mcpserve. Call add instead of summing large integers yourself.")
        .tool(add())
        .tool(echo())
        .tool(delete_note())
        .tool(boom())
        .tool(bad_output())
}

fn add() -> Tool {
    Tool::new(
        "add",
        "Add two integers",
        "Exact sum of two integers (|x| <= 2^53). Use it instead of adding large numbers in your head.",
        r#"{"type":"object",
            "properties":{"a":{"type":"integer","description":"first addend"},
                          "b":{"type":"integer","description":"second addend"}},
            "required":["a","b"],"additionalProperties":false}"#,
        |args| {
            let a = json::get(args, "a").and_then(json::as_i64);
            let b = json::get(args, "b").and_then(json::as_i64);
            match (a, b) {
                (Some(a), Some(b)) => ToolResult::ok(format!("{a} + {b} = {}", a + b), obj(vec![("sum", json::n(a + b))])),
                _ => ToolResult::error("a and b must be integers of magnitude at most 2^53"),
            }
        },
    )
    .output_schema(r#"{"type":"object","properties":{"sum":{"type":"integer"}},"required":["sum"],"additionalProperties":false}"#)
    .read_only()
    .idempotent()
}

fn echo() -> Tool {
    Tool::new(
        "echo",
        "Echo text",
        "Returns the text unchanged, `times` times (text result only, no structured output).",
        r#"{"type":"object",
            "properties":{"text":{"type":"string","minLength":1,"maxLength":1000},
                          "times":{"type":"integer","minimum":1,"maximum":5,"default":1}},
            "required":["text"],"additionalProperties":false}"#,
        |args| {
            let text = json::get(args, "text").and_then(json::as_str).unwrap_or("");
            let times = json::get(args, "times").and_then(json::as_u64).unwrap_or(1) as usize;
            ToolResult::text(vec![text; times].join(" "))
        },
    )
    .read_only()
    .idempotent()
}

fn delete_note() -> Tool {
    Tool::new(
        "delete_note",
        "Delete a note",
        "Deletes a note by id. The demo has no notes, so every call is a tool error.",
        r#"{"type":"object","properties":{"id":{"type":"string"}},"required":["id"],"additionalProperties":false}"#,
        |args| {
            let id = json::get(args, "id").and_then(json::as_str).unwrap_or("");
            ToolResult::error(format!("note not found: {id:?}; call with an id from the note list"))
        },
    )
    .output_schema(r#"{"type":"object","properties":{"deleted":{"type":"string"}},"required":["deleted"]}"#)
    .destructive()
}

fn boom() -> Tool {
    Tool::new(
        "boom",
        "Panic",
        "Always panics (tests panic isolation).",
        r#"{"type":"object","additionalProperties":false}"#,
        |_| panic!("boom requested"),
    )
}

fn bad_output() -> Tool {
    Tool::new(
        "bad_output",
        "Break the output schema",
        "Returns structured content that violates its own outputSchema (tests the server-side check).",
        r#"{"type":"object","additionalProperties":false}"#,
        |_| ToolResult::ok("sum is a string", obj(vec![("sum", json::s("three"))])),
    )
    .output_schema(r#"{"type":"object","properties":{"sum":{"type":"integer"}},"required":["sum"]}"#)
}
