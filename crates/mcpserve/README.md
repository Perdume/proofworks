# mcpserve

A zero-dependency [Model Context Protocol](https://modelcontextprotocol.io) (MCP)
**stdio server layer** for Rust command-line tools. One `Server` answers both
the stateless **2026-07-28** protocol and the older **`initialize` handshake**
(2025-11-25, 2025-06-18, 2025-03-26, 2024-11-05) on the same stdin/stdout,
checks every tool call against the tool's input schema, and keeps serving when
a handler panics.

```rust,no_run
use mcpserve::{json, Server, Tool, ToolResult};

fn main() -> std::io::Result<()> {
    let add = Tool::new(
        "add",
        "Add two integers",
        "Exact integer sum. Use instead of adding large numbers in your head.",
        r#"{"type":"object","properties":{"a":{"type":"integer"},"b":{"type":"integer"}},
            "required":["a","b"],"additionalProperties":false}"#,
        |args| {
            let a = json::as_i64(json::get(args, "a").unwrap()).unwrap();
            let b = json::as_i64(json::get(args, "b").unwrap()).unwrap();
            ToolResult::ok(format!("{a} + {b} = {}", a + b), json::obj(vec![("sum", json::n(a + b))]))
        },
    )
    .output_schema(r#"{"type":"object","properties":{"sum":{"type":"integer"}},"required":["sum"]}"#)
    .read_only()
    .idempotent();

    Server::new("calc", env!("CARGO_PKG_VERSION"))
        .instructions("Call add instead of summing large integers yourself.")
        .tool(add)
        .serve_stdio()
}
```

```sh
claude mcp add calc -- /path/to/calc        # Claude Code
```

The handler only runs with arguments that passed the schema. A model that sends
`{"a": 2, "b": "3"}` gets a tool error it can act on, not a crash or a guess:

```json
{"content":[{"type":"text","text":"Invalid arguments for tool add: $.b: expected integer, got string \"3\""}],"isError":true}
```

## Why this crate

- **Zero dependencies.** `std` only, `#![forbid(unsafe_code)]`, no threads, no
  async runtime, no serde. Its one dependency is this workspace's own
  [`jcs`](../jcs) JSON crate. A tool binary stays small and `cargo install`
  needs nothing else.
- **Both protocol eras.** Clients built on the 2025 SDKs send `initialize`;
  clients on the 2026-07-28 revision send `server/discover` or stateless
  requests with `_meta`. mcpserve answers both, and shapes every result for the
  version the client speaks (see the table below), so an old client never sees
  a field its revision does not define.
- **Checked against the source of truth.** Every response is validated against
  the official `schema.json` of its revision in *strict* mode, the official
  2026-07-28 example requests get the official example responses, and the
  official TypeScript SDK clients (1.32.2 and 2.5.0, in four connection modes)
  drive a real server process. See [Verification](#verification).
- **Model-friendly errors.** Schema violations name the field and the
  expectation (`$.paths[3]: expected string, got number 5`,
  `$: unknown property "path" (allowed: "paths", "root")`), as a tool error the
  model can correct, the way the MCP specification asks.

## Protocol support

| | 2024-11-05 | 2025-03-26 | 2025-06-18 | 2025-11-25 | 2026-07-28 |
|---|---|---|---|---|---|
| how the client starts | `initialize` | `initialize` | `initialize` | `initialize` | `server/discover` or any request with `_meta` protocol version |
| `tools/list`, `tools/call`, `ping` | yes | yes | yes | yes | yes |
| tool `annotations` (all four hints sent explicitly) | — | yes | yes | yes | yes |
| tool `title`, `outputSchema`, `structuredContent` | — | — | yes | yes | yes |
| `resultType`, `serverInfo` in `_meta`, `ttlMs`/`cacheScope` | — | — | — | — | yes |
| JSON-RPC batches | accepted from any client (2025-03-26 defined them) | | | | |

- **Era per request.** A request carrying
  `_meta["io.modelcontextprotocol/protocolVersion"]` is served statelessly by
  that version (an unknown one gets `-32022` with the supported list). Without
  it, the version negotiated by `initialize` applies; without either, requests
  are served as 2025-11-25. `server/discover` is always answered in the
  2026-07-28 shape. Both eras can mix on one process.
- **`initialize`** echoes the client's version when supported, otherwise
  answers `2025-11-25` (the newest version that has the handshake).
- **Results.** `tools/call` returns two text blocks, the one-sentence summary
  and the JSON of the structured result (for clients that ignore
  `structuredContent`), plus `structuredContent` where the revision has it and
  `isError` always.
- **Tool list** is returned in registration order (deterministic, as
  2026-07-28 recommends), on one page; `ttlMs` defaults to one hour
  (`Server::ttl_ms`).

### Errors

| situation | answer |
|---|---|
| line is not JSON, or nested deeper than 128 levels | `-32700 Parse error: ...`, no `id` member |
| not an object, `jsonrpc` not `"2.0"`, bad `id` or `method` | `-32600 Invalid Request: ...` |
| a string with half of a surrogate pair (`"\ud800"`), or a number beyond a 64-bit float (`1e999`) | `-32600 Invalid Request: ...` with the request's `id`; in a batch, for every request of it |
| line longer than the limit (32 MiB, `Server::max_message_bytes`) | `-32600`, the line is skipped without buffering it |
| unknown method (e.g. `resources/list`, `subscriptions/listen`) | `-32601 Method not found: <method>` |
| unknown tool | `-32602 Unknown tool: <name>`, `data.available` lists the tools |
| `params`/`name`/`arguments` of the wrong type, foreign `cursor` | `-32602 Invalid params for <method>: ...` |
| unsupported `_meta` protocol version | `-32022 Unsupported protocol version`, `data: {supported, requested}` |
| arguments break the input schema | tool result with `isError: true` and the list of problems |
| handler returns `ToolResult::error` | tool result with `isError: true` |
| handler panics | `-32603 Internal error: tool <name> panicked: <message>`; the server keeps serving |
| handler output breaks its own `outputSchema` | `-32603 Internal error: ...` (a server bug; clients would reject the data) |

Notifications (`notifications/initialized`, `notifications/cancelled`, …) and
responses from the client are never answered. When the request id cannot be
read, the error response omits `id` as the MCP schema (2025-11-25 and later)
defines it; MCP ids are never null and SDK clients reject `"id": null`.

Panic isolation uses `catch_unwind`, so it needs `panic = "unwind"` (the
default; this workspace's release profile sets it explicitly).

## API

| item | what it is |
|---|---|
| `Server::new(name, version)` `.title()` `.instructions()` `.tool()` `.ttl_ms()` `.max_message_bytes()` | builder |
| `Server::serve(input, output)`, `Server::serve_stdio()` | line loop until end of input (or the client stops reading) |
| `Server::handle(line) -> Option<String>` | one JSON-RPC message in, one line out |
| `Server::call(name, &args) -> Result<ToolResult, CallError>` | `tools/call` without JSON-RPC, for a CLI `call` command |
| `Server::tools()`, `Server::tool_definitions()` | registered tools; their `tools/list` JSON |
| `Tool::new(name, title, description, input_schema_json, handler)` `.output_schema()` `.read_only()` `.destructive()` `.idempotent()` `.open_world()` | a tool; mistakes in the definition panic at build time so the first test catches them |
| `ToolResult::ok(summary, structured)`, `::text(summary)`, `::error(message)` | handler results |
| `mcpserve::json` | `parse`, `to_string`, `to_string_pretty`, `get`, `as_str`/`as_u64`/`as_i64`/`as_f64`/`as_bool`/`as_array`/`as_object`, `obj`, `arr`, `s`, `n`, `b`, `strs`, `equal` over `jcs::Json` (insertion-ordered objects) |
| `mcpserve::schema` | `validate(schema, value)` and `check(schema)` for the subset below |

`Tool::new` requires the input schema root to be
`{"type": "object", ..., "additionalProperties": false}`: arguments are always
an object, and a misspelled argument must be reported rather than ignored.

Handlers must not write to stdout (`println!`): on stdio, stdout carries only
MCP messages and one stray line breaks the client. Log with `eprintln!`.

### Schema subset

`type` (one name or a list), `properties`, `required`,
`additionalProperties` (`true`/`false`), `items` (one schema), `enum`,
`const`, `minimum`, `maximum`, `minItems`, `maxItems`, `minLength`,
`maxLength` (Unicode code points), `anyOf`, `oneOf`; annotations
`description`, `title`, `default`, `examples`, `$schema`. **Any other keyword
is an error**, not silently ignored: a schema that says `"pattern"` must not
pass values its author meant to reject. `schema::check` reports it with a JSON
Pointer (`#/properties/x: unsupported keyword "pattern"`).

## Verification

`make verify` (from this directory, or `make verify.mcpserve` at the root):

- **schema subset**: a 44-case accept/reject table for every keyword, and the
  whitelist test (unsupported keywords, malformed keyword values).
- **conversations**: modern discover → list → call; `initialize` →
  `initialized` → list → call for each legacy revision with the exact member
  set per version; `-32022`; a 24-case JSON-RPC error table; a nesting bomb;
  notifications; batches; schema violations; three rounds of panic isolation;
  the output-schema guard; `serve()` over buffers (CRLF, blank lines, invalid
  UTF-8, oversize lines, no final newline); build-time panics for bad tool
  definitions.
- **official schemas** (`tests/spec/`): every response of those conversations
  validates against the `schema.json` of its revision, 2024-11-05 through
  2026-07-28, in strict mode: a member the revision does not define is an
  error (e.g. `structuredContent` sent to a 2025-03-26 client). Mutating the
  server to leak `title` to 2024-11-05, `structuredContent` to old clients, or
  to drop `resultType` makes these tests fail.
- **official examples**: the spec's 2026-07-28 example requests
  (`server/discover`, `tools/list`, `tools/call`) produce the spec's example
  responses, member for member, apart from documented differences (we list
  every supported version, serve no resources, add tool annotations and
  `additionalProperties: false`); unknown tool, malformed call, parse error and
  `-32022` match the spec's examples.
- **real process**: [`examples/demo.rs`](examples/demo.rs) over pipes: only
  JSON on stdout, the panic report on stderr, exit status 0 at end of input.

`make verify-full` adds:

- **spec-drift**: re-fetches the official schemas and examples at the pinned
  commit ([`research/mcpserve/fetch_spec.py`](../../research/mcpserve/fetch_spec.py))
  and fails on any byte difference.
- **interop** ([`interop/run.mjs`](interop/run.mjs)): the official MCP
  TypeScript SDK clients drive the demo binary: `@modelcontextprotocol/sdk`
  1.32.2 (2025-11-25 handshake) and `@modelcontextprotocol/client` 2.5.0
  pinned to 2026-07-28, in `auto` negotiation, and in its default legacy mode.
  Each lists tools, calls them (the SDK validates `structuredContent` against
  `outputSchema`), sends bad arguments, hits the panicking tool, and checks the
  server still answers: 37 checks, all passing (2026-12-09).

## Not in scope

HTTP transports; resources, prompts and completions; sampling, elicitation and
roots (deprecated in 2026-07-28); `subscriptions/listen` and list-changed
notifications (the tool list never changes); progress and log notifications;
cancelling a running call (requests run one at a time, so a cancellation
always arrives after the answer). Integer ids above 2^53 lose precision
(JSON numbers are doubles here).

## License

MIT OR Apache-2.0. The vendored test data in `tests/spec/` comes from the MCP
specification (Apache-2.0; older contributions MIT), see
[`tests/spec/SOURCE.md`](tests/spec/SOURCE.md).
