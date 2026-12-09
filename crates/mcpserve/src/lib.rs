//! **mcpserve**: a zero-dependency [Model Context Protocol](https://modelcontextprotocol.io)
//! server layer for tools served over stdio.
//!
//! One [`Server`] speaks both protocol eras on the same stdin/stdout:
//!
//! - **modern** (2026-07-28): stateless requests that carry
//!   `_meta["io.modelcontextprotocol/protocolVersion"]`, `server/discover`,
//!   `resultType` and `serverInfo` on every result, `ttlMs`/`cacheScope` on
//!   cacheable results, `-32022` for versions it does not speak;
//! - **legacy** (2025-11-25, 2025-06-18, 2025-03-26, 2024-11-05): the
//!   `initialize` handshake, with each result shaped for the negotiated
//!   version (no `title`/`outputSchema`/`structuredContent` before 2025-06-18,
//!   no tool annotations before 2025-03-26).
//!
//! Tool arguments are checked against the tool's input schema before the
//! handler runs; a mismatch comes back as a tool error (`isError: true`) that
//! names the bad field, so the model can fix the call. A handler that panics
//! produces a JSON-RPC internal error and the server keeps serving.
//!
//! The crate uses `std` only (no threads, no async) and depends on nothing but
//! the workspace's `jcs` JSON crate.
//!
//! ```
//! use mcpserve::{json, Server, Tool, ToolResult};
//!
//! let add = Tool::new(
//!     "add",
//!     "Add two integers",
//!     "Exact integer sum. Use instead of adding large numbers in your head.",
//!     r#"{"type":"object","properties":{"a":{"type":"integer"},"b":{"type":"integer"}},
//!         "required":["a","b"],"additionalProperties":false}"#,
//!     |args| {
//!         let a = json::as_i64(json::get(args, "a").unwrap()).unwrap();
//!         let b = json::as_i64(json::get(args, "b").unwrap()).unwrap();
//!         ToolResult::ok(format!("{a} + {b} = {}", a + b), json::obj(vec![("sum", json::n(a + b))]))
//!     },
//! )
//! .output_schema(r#"{"type":"object","properties":{"sum":{"type":"integer"}},"required":["sum"]}"#)
//! .read_only()
//! .idempotent();
//!
//! let mut server = Server::new("demo", "0.1.0").instructions("Arithmetic you can trust.").tool(add);
//!
//! // What `tools/call` does, without the JSON-RPC envelope (a CLI can use this):
//! let result = server.call("add", &json::parse(r#"{"a":2,"b":3}"#).unwrap()).unwrap();
//! assert_eq!(json::to_string(result.structured.as_ref().unwrap()), r#"{"sum":5}"#);
//!
//! // One JSON-RPC line in, one line out (2026-07-28, stateless):
//! let reply = server.handle(r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
//!     "_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"},
//!     "name":"add","arguments":{"a":2,"b":"3"}}}"#).unwrap();
//! assert!(reply.contains(r#""isError":true"#));
//! assert!(reply.contains(r#"$.b: expected integer, got string \"3\""#));
//!
//! // A real server: server.serve_stdio()
//! ```
#![forbid(unsafe_code)]

use std::fmt;
use std::panic::{self, AssertUnwindSafe};

pub mod json;
mod protocol;
pub mod schema;

pub use jcs::Json;

/// The README's Rust examples are compiled as doctests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

/// The newest protocol revision this crate speaks.
pub const LATEST_PROTOCOL_VERSION: &str = "2026-07-28";

/// Every protocol revision this crate speaks, newest first. `server/discover`
/// and the `-32022` error advertise this list.
pub const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &["2026-07-28", "2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// Default cap on one stdio message (one line), in bytes.
pub const DEFAULT_MAX_MESSAGE_BYTES: usize = 32 * 1024 * 1024;

/// Default `ttlMs` on `server/discover` and `tools/list` results: one hour.
/// The tool list of a [`Server`] never changes while it runs.
pub const DEFAULT_TTL_MS: u64 = 3_600_000;

// ---------------------------------------------------------------------------
// Tools
// ---------------------------------------------------------------------------

/// Hints a client may show or use to decide on confirmation prompts.
///
/// Every hint is sent explicitly (the protocol's defaults for missing hints
/// are `destructiveHint: true` and `openWorldHint: true`, the opposite of a
/// local, closed-world tool's), so `Annotations::default()` describes a tool
/// that writes, is not idempotent, and talks to nothing outside the machine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Annotations {
    /// The tool does not modify its environment (`readOnlyHint`).
    pub read_only: bool,
    /// The tool may overwrite or delete (`destructiveHint`).
    pub destructive: bool,
    /// Repeating a call with the same arguments has no further effect (`idempotentHint`).
    pub idempotent: bool,
    /// The tool reaches external systems such as the network (`openWorldHint`).
    pub open_world: bool,
}

/// What a tool handler returns.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolResult {
    /// One sentence for the model; the first text block of the result.
    pub summary: String,
    /// The structured result (`structuredContent`); also sent as a JSON text
    /// block so clients that ignore structured output still see it.
    pub structured: Option<Json>,
    /// The tool failed (`isError: true`); `summary` says why and how to fix it.
    pub is_error: bool,
}

impl ToolResult {
    /// A successful result with structured content.
    pub fn ok(summary: impl Into<String>, structured: Json) -> ToolResult {
        ToolResult { summary: summary.into(), structured: Some(structured), is_error: false }
    }

    /// A successful result with text only (for tools without an output schema).
    pub fn text(summary: impl Into<String>) -> ToolResult {
        ToolResult { summary: summary.into(), structured: None, is_error: false }
    }

    /// A tool error (`isError: true`). Say concretely what was wrong and what
    /// to send instead: the model reads this and retries.
    pub fn error(message: impl Into<String>) -> ToolResult {
        ToolResult { summary: message.into(), structured: None, is_error: true }
    }
}

/// The function behind a tool: receives the (schema-checked) arguments object.
pub type Handler = Box<dyn Fn(&Json) -> ToolResult + Send + Sync>;

/// One tool: its MCP definition and its handler.
pub struct Tool {
    /// Machine name, e.g. `gitignore_check` (1 to 128 of `A-Z a-z 0-9 _ - .`).
    pub name: String,
    /// Human-readable name.
    pub title: String,
    /// When to call this tool, and what it answers instead of a guess.
    pub description: String,
    /// JSON Schema for the arguments object (see [`schema`] for the subset).
    pub input_schema: Json,
    /// JSON Schema for `structuredContent`, if the tool returns structured output.
    pub output_schema: Option<Json>,
    /// Behaviour hints.
    pub annotations: Annotations,
    /// The implementation.
    pub handler: Handler,
}

impl fmt::Debug for Tool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tool")
            .field("name", &self.name)
            .field("title", &self.title)
            .field("input_schema", &json::to_string(&self.input_schema))
            .field("output_schema", &self.output_schema.as_ref().map(json::to_string))
            .field("annotations", &self.annotations)
            .finish_non_exhaustive()
    }
}

impl Tool {
    /// A tool whose input schema is given as JSON text.
    ///
    /// # Panics
    ///
    /// On a programming error, so that the first test that builds the server
    /// catches it: an invalid tool name, schema text that is not JSON, a
    /// schema outside the [`schema`] subset, or a root that is not
    /// `{"type": "object", ..., "additionalProperties": false}` (arguments are
    /// always an object, and a misspelled argument name must be reported, not
    /// ignored).
    pub fn new(
        name: &str,
        title: &str,
        description: &str,
        input_schema: &str,
        handler: impl Fn(&Json) -> ToolResult + Send + Sync + 'static,
    ) -> Tool {
        if !valid_tool_name(name) {
            panic!("mcpserve: tool name {name:?} must be 1 to 128 characters of A-Z a-z 0-9 _ - .");
        }
        let input_schema = parse_schema(name, "input", input_schema);
        if json::get(&input_schema, "additionalProperties") != Some(&Json::Bool(false)) {
            panic!("mcpserve: tool {name}: input schema root must set \"additionalProperties\": false");
        }
        Tool {
            name: name.to_string(),
            title: title.to_string(),
            description: description.to_string(),
            input_schema,
            output_schema: None,
            annotations: Annotations::default(),
            handler: Box::new(handler),
        }
    }

    /// Declare the schema of the structured result (JSON text, root
    /// `"type": "object"`). Every successful result must then carry
    /// structured content that matches it; otherwise the call fails with an
    /// internal error instead of sending clients data they will reject.
    ///
    /// # Panics
    ///
    /// Same rules as [`Tool::new`] (except `additionalProperties`).
    pub fn output_schema(mut self, schema: &str) -> Tool {
        self.output_schema = Some(parse_schema(&self.name, "output", schema));
        self
    }

    /// Mark the tool read-only (`readOnlyHint`); clears `destructive`.
    pub fn read_only(mut self) -> Tool {
        self.annotations.read_only = true;
        self.annotations.destructive = false;
        self
    }

    /// Mark the tool destructive (`destructiveHint`): it may overwrite or delete.
    pub fn destructive(mut self) -> Tool {
        self.annotations.destructive = true;
        self.annotations.read_only = false;
        self
    }

    /// Mark the tool idempotent (`idempotentHint`).
    pub fn idempotent(mut self) -> Tool {
        self.annotations.idempotent = true;
        self
    }

    /// Mark the tool open-world (`openWorldHint`): it reaches external systems.
    pub fn open_world(mut self) -> Tool {
        self.annotations.open_world = true;
        self
    }
}

fn valid_tool_name(name: &str) -> bool {
    (1..=128).contains(&name.len()) && name.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
}

fn parse_schema(tool: &str, which: &str, text: &str) -> Json {
    let schema = json::parse(text).unwrap_or_else(|e| panic!("mcpserve: tool {tool}: {which} schema is not JSON ({e})"));
    if let Err(e) = schema::check(&schema) {
        panic!("mcpserve: tool {tool}: {which} schema: {e}");
    }
    if json::get(&schema, "type").and_then(json::as_str) != Some("object") {
        panic!("mcpserve: tool {tool}: {which} schema root must be {{\"type\": \"object\", ...}}");
    }
    schema
}

/// Why [`Server::call`] could not run a tool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallError {
    /// No tool has this name.
    UnknownTool(String),
}

impl fmt::Display for CallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CallError::UnknownTool(name) => write!(f, "unknown tool: {name}"),
        }
    }
}

impl std::error::Error for CallError {}

// ---------------------------------------------------------------------------
// Server
// ---------------------------------------------------------------------------

/// An MCP server: identity, instructions, tools, and the legacy session state
/// (the version an `initialize` negotiated).
pub struct Server {
    name: String,
    version: String,
    title: Option<String>,
    instructions: Option<String>,
    tools: Vec<Tool>,
    ttl_ms: u64,
    max_message_bytes: usize,
    legacy: Option<protocol::Rev>,
}

impl fmt::Debug for Server {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Server")
            .field("name", &self.name)
            .field("version", &self.version)
            .field("tools", &self.tools.iter().map(|t| t.name.as_str()).collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

/// Outcome of running a tool by name.
pub(crate) enum Run {
    Unknown,
    Done(ToolResult),
    /// A server bug: the handler panicked or broke its output schema.
    Internal(String),
}

impl Server {
    /// A server with no tools. `name` and `version` identify it to clients
    /// (`serverInfo`).
    pub fn new(name: &str, version: &str) -> Server {
        Server {
            name: name.to_string(),
            version: version.to_string(),
            title: None,
            instructions: None,
            tools: Vec::new(),
            ttl_ms: DEFAULT_TTL_MS,
            max_message_bytes: DEFAULT_MAX_MESSAGE_BYTES,
            legacy: None,
        }
    }

    /// Human-readable server name (`serverInfo.title`).
    pub fn title(mut self, title: &str) -> Server {
        self.title = Some(title.to_string());
        self
    }

    /// Guidance a client may add to the model's system prompt: when to use
    /// these tools instead of answering from memory.
    pub fn instructions(mut self, text: &str) -> Server {
        self.instructions = Some(text.to_string());
        self
    }

    /// Add a tool. `tools/list` returns tools in the order they were added.
    ///
    /// # Panics
    ///
    /// If a tool with the same name was already added.
    pub fn tool(mut self, tool: Tool) -> Server {
        if self.tools.iter().any(|t| t.name == tool.name) {
            panic!("mcpserve: tool {} is registered twice", tool.name);
        }
        self.tools.push(tool);
        self
    }

    /// Cache lifetime advertised on `server/discover` and `tools/list`
    /// (default [`DEFAULT_TTL_MS`]).
    pub fn ttl_ms(mut self, ms: u64) -> Server {
        self.ttl_ms = ms;
        self
    }

    /// Longest stdio message [`Server::serve`] accepts (default
    /// [`DEFAULT_MAX_MESSAGE_BYTES`]); a longer line is skipped and answered
    /// with an Invalid Request error.
    pub fn max_message_bytes(mut self, bytes: usize) -> Server {
        self.max_message_bytes = bytes;
        self
    }

    /// The registered tools, in registration order.
    pub fn tools(&self) -> &[Tool] {
        &self.tools
    }

    /// The tool definitions exactly as `tools/list` sends them for the newest
    /// protocol version (a JSON array), e.g. for a CLI's `tools` command.
    pub fn tool_definitions(&self) -> Json {
        Json::Array(self.tools.iter().map(|t| protocol::tool_json(t, protocol::Rev::LATEST)).collect())
    }

    /// Run a tool the way `tools/call` does (arguments checked against the
    /// input schema first), without JSON-RPC. A handler panic or a result
    /// that breaks the output schema becomes a [`ToolResult::error`] that
    /// starts with `internal error:`.
    pub fn call(&self, name: &str, arguments: &Json) -> Result<ToolResult, CallError> {
        match self.run(name, arguments) {
            Run::Unknown => Err(CallError::UnknownTool(name.to_string())),
            Run::Done(result) => Ok(result),
            Run::Internal(message) => Ok(ToolResult::error(format!("internal error: {message}"))),
        }
    }

    pub(crate) fn run(&self, name: &str, arguments: &Json) -> Run {
        let Some(tool) = self.tools.iter().find(|t| t.name == name) else {
            return Run::Unknown;
        };
        if let Err(problems) = schema::validate(&tool.input_schema, arguments) {
            return Run::Done(ToolResult::error(format!("Invalid arguments for tool {name}: {problems}")));
        }
        let result = match panic::catch_unwind(AssertUnwindSafe(|| (tool.handler)(arguments))) {
            Ok(result) => result,
            Err(payload) => {
                let message = payload
                    .downcast_ref::<&str>()
                    .map(|s| s.to_string())
                    .or_else(|| payload.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "non-string panic payload".to_string());
                return Run::Internal(format!("tool {name} panicked: {message}"));
            }
        };
        if !result.is_error {
            if let Some(output_schema) = &tool.output_schema {
                match &result.structured {
                    None => {
                        return Run::Internal(format!("tool {name} declares an outputSchema but returned no structured content"));
                    }
                    Some(value) => {
                        if let Err(problems) = schema::validate(output_schema, value) {
                            return Run::Internal(format!(
                                "tool {name} returned structured content that does not match its outputSchema: {problems}"
                            ));
                        }
                    }
                }
            }
        }
        Run::Done(result)
    }
}
