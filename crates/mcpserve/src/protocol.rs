//! JSON-RPC framing and the MCP methods: era detection, per-version result
//! shapes, and the stdio loop.

use std::io::{self, BufRead, Write};

use crate::json::{self, arr, b, n, obj, s, strs, Json, ParseError};
use crate::{Run, Server, Tool, ToolResult, SUPPORTED_PROTOCOL_VERSIONS};

/// Protocol revisions, oldest first (so `>=` reads "has the feature").
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Rev {
    V2024_11_05,
    V2025_03_26,
    V2025_06_18,
    V2025_11_25,
    V2026_07_28,
}

impl Rev {
    pub(crate) const LATEST: Rev = Rev::V2026_07_28;
    /// What `initialize` answers when the client asks for a version it does not know.
    const LATEST_LEGACY: Rev = Rev::V2025_11_25;

    fn parse(text: &str) -> Option<Rev> {
        Some(match text {
            "2024-11-05" => Rev::V2024_11_05,
            "2025-03-26" => Rev::V2025_03_26,
            "2025-06-18" => Rev::V2025_06_18,
            "2025-11-25" => Rev::V2025_11_25,
            "2026-07-28" => Rev::V2026_07_28,
            _ => return None,
        })
    }

    fn as_str(self) -> &'static str {
        match self {
            Rev::V2024_11_05 => "2024-11-05",
            Rev::V2025_03_26 => "2025-03-26",
            Rev::V2025_06_18 => "2025-06-18",
            Rev::V2025_11_25 => "2025-11-25",
            Rev::V2026_07_28 => "2026-07-28",
        }
    }

    /// Stateless, per-request-metadata era (2026-07-28 and later).
    fn modern(self) -> bool {
        self >= Rev::V2026_07_28
    }
}

const META_PROTOCOL_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const META_SERVER_INFO: &str = "io.modelcontextprotocol/serverInfo";

const PARSE_ERROR: i32 = -32700;
const INVALID_REQUEST: i32 = -32600;
const METHOD_NOT_FOUND: i32 = -32601;
const INVALID_PARAMS: i32 = -32602;
const INTERNAL_ERROR: i32 = -32603;
const UNSUPPORTED_PROTOCOL_VERSION: i32 = -32022;

/// A JSON-RPC error to send back: code, message, optional data.
type Failure = (i32, String, Option<Json>);

/// An error response. `id: None` (the id could not be read) omits the member,
/// as the MCP schema (2025-11-25 and later) defines it; MCP request ids are
/// never null and SDK clients reject `"id": null`.
fn error_response(id: Option<Json>, (code, message, data): Failure) -> Json {
    let mut error = vec![("code", n(code)), ("message", s(message))];
    if let Some(data) = data {
        error.push(("data", data));
    }
    let mut out = vec![("jsonrpc", s("2.0"))];
    if let Some(id) = id {
        out.push(("id", id));
    }
    out.push(("error", obj(error)));
    obj(out)
}

fn invalid_request(id: Option<Json>, why: &str) -> Json {
    error_response(id, (INVALID_REQUEST, format!("Invalid Request: {why}"), None))
}

fn text_block(text: &str) -> Json {
    obj(vec![("type", s("text")), ("text", s(text))])
}

/// The tool definition as `tools/list` sends it to a client speaking `rev`.
pub(crate) fn tool_json(tool: &Tool, rev: Rev) -> Json {
    let mut out = vec![("name", s(&tool.name))];
    if rev >= Rev::V2025_06_18 && !tool.title.is_empty() {
        out.push(("title", s(&tool.title)));
    }
    out.push(("description", s(&tool.description)));
    out.push(("inputSchema", tool.input_schema.clone()));
    if rev >= Rev::V2025_06_18 {
        if let Some(schema) = &tool.output_schema {
            out.push(("outputSchema", schema.clone()));
        }
    }
    if rev >= Rev::V2025_03_26 {
        let a = tool.annotations;
        let mut hints = Vec::new();
        if !tool.title.is_empty() {
            hints.push(("title", s(&tool.title)));
        }
        hints.push(("readOnlyHint", b(a.read_only)));
        hints.push(("destructiveHint", b(a.destructive && !a.read_only)));
        hints.push(("idempotentHint", b(a.idempotent)));
        hints.push(("openWorldHint", b(a.open_world)));
        out.push(("annotations", obj(hints)));
    }
    obj(out)
}

/// The `CallToolResult` for a client speaking `rev`.
fn call_result_json(result: &ToolResult, rev: Rev) -> Json {
    let mut content = vec![text_block(&result.summary)];
    if let Some(structured) = &result.structured {
        content.push(text_block(&json::to_string(structured)));
    }
    let mut out = vec![("content", arr(content))];
    if let Some(structured) = &result.structured {
        // structuredContent exists from 2025-06-18; before 2026-07-28 it must be an object.
        if rev >= Rev::V2025_06_18 && (rev.modern() || matches!(structured, Json::Object(_))) {
            out.push(("structuredContent", structured.clone()));
        }
    }
    out.push(("isError", b(result.is_error)));
    obj(out)
}

/// Outcome of reading one line from the input.
enum Line {
    Eof,
    Message,
    TooLarge,
}

/// Read one `\n`-terminated message into `buf` (the last line may lack the
/// terminator). A line longer than `limit` bytes is consumed and dropped.
fn read_line<R: BufRead>(input: &mut R, buf: &mut Vec<u8>, limit: usize) -> io::Result<Line> {
    let mut seen = false;
    let mut too_large = false;
    loop {
        let available = match input.fill_buf() {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if available.is_empty() {
            return Ok(match (seen, too_large) {
                (false, _) => Line::Eof,
                (true, true) => Line::TooLarge,
                (true, false) => Line::Message,
            });
        }
        seen = true;
        let (chunk_len, done) = match available.iter().position(|&c| c == b'\n') {
            Some(i) => (i + 1, true),
            None => (available.len(), false),
        };
        if !too_large {
            // Room for the content plus "\r\n".
            if buf.len() + chunk_len > limit.saturating_add(2) {
                too_large = true;
                buf.clear();
            } else {
                buf.extend_from_slice(&available[..chunk_len]);
            }
        }
        input.consume(chunk_len);
        if done {
            if !too_large {
                let mut content = buf.len();
                for terminator in *b"\n\r" {
                    if content > 0 && buf[content - 1] == terminator {
                        content -= 1;
                    }
                }
                if content > limit {
                    too_large = true;
                }
            }
            return Ok(if too_large { Line::TooLarge } else { Line::Message });
        }
    }
}

impl Server {
    /// Handle one JSON-RPC message (one stdio line; a trailing `\n` or `\r\n`
    /// is allowed) and return the response line, or `None` when nothing is to
    /// be sent (notifications, responses, blank lines).
    pub fn handle(&mut self, line: &str) -> Option<String> {
        let text = line.strip_suffix('\n').unwrap_or(line);
        let text = text.strip_suffix('\r').unwrap_or(text);
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        if text.bytes().all(|c| matches!(c, b' ' | b'\t' | b'\r' | b'\n')) {
            return None;
        }
        // A value that no `Json` holds does not keep the rest of the line from
        // being read: the sender waits for an answer with the id of its request.
        let (parsed, refusal) = match json::parse(text) {
            Err(e @ (ParseError::LoneSurrogate | ParseError::NotADouble)) => (json::parse_with_stand_ins(text), Some(e.to_string())),
            parsed => (parsed, None),
        };
        let reply = match parsed {
            Err(e) => Some(error_response(None, (PARSE_ERROR, format!("Parse error: {e}"), None))),
            Ok(Json::Array(batch)) => self.batch(batch, refusal.as_deref()),
            Ok(message) => self.message(message, refusal.as_deref()),
        };
        reply.map(|r| json::to_string(&r))
    }

    /// Serve line-delimited JSON-RPC: read `input` until end of file, write
    /// each response as one line to `output` and flush it. Returns `Ok(())`
    /// at end of input, or when the client stops reading (broken pipe).
    /// Nothing but MCP messages is written to `output`.
    pub fn serve<R: BufRead, W: Write>(&mut self, mut input: R, mut output: W) -> io::Result<()> {
        let mut buf = Vec::new();
        loop {
            buf.clear();
            let reply = match read_line(&mut input, &mut buf, self.max_message_bytes)? {
                Line::Eof => return Ok(()),
                Line::TooLarge => Some(json::to_string(&invalid_request(
                    None,
                    &format!("message exceeds {} bytes", self.max_message_bytes),
                ))),
                Line::Message => match std::str::from_utf8(&buf) {
                    Ok(text) => self.handle(text),
                    Err(_) => Some(json::to_string(&error_response(
                        None,
                        (PARSE_ERROR, "Parse error: message is not valid UTF-8".to_string(), None),
                    ))),
                },
            };
            if let Some(reply) = reply {
                let written = output
                    .write_all(reply.as_bytes())
                    .and_then(|()| output.write_all(b"\n"))
                    .and_then(|()| output.flush());
                match written {
                    Ok(()) => {}
                    Err(e) if e.kind() == io::ErrorKind::BrokenPipe => return Ok(()),
                    Err(e) => return Err(e),
                }
            }
        }
    }

    /// [`Server::serve`] on the process's stdin and stdout.
    pub fn serve_stdio(&mut self) -> io::Result<()> {
        let stdin = io::stdin();
        let stdout = io::stdout();
        self.serve(stdin.lock(), stdout.lock())
    }

    /// A JSON-RPC batch (2025-03-26 allowed them; accepted for any client).
    fn batch(&mut self, messages: Vec<Json>, refusal: Option<&str>) -> Option<Json> {
        if messages.is_empty() {
            return Some(invalid_request(None, "empty batch"));
        }
        let replies: Vec<Json> = messages.into_iter().filter_map(|m| self.message(m, refusal)).collect();
        if replies.is_empty() {
            None
        } else {
            Some(Json::Array(replies))
        }
    }

    /// `refusal` is why the line was read with stand-ins: a request in it is
    /// answered with that error and not carried out.
    fn message(&mut self, message: Json, refusal: Option<&str>) -> Option<Json> {
        if !matches!(message, Json::Object(_)) {
            return Some(invalid_request(None, "a message must be a JSON object"));
        }
        if let Some(why) = refusal {
            // Something may stand in for the id itself, which is then lost.
            let lost = match json::get(&message, "id") {
                Some(Json::Null) => true,
                Some(Json::String(id)) => id.contains('\u{fffd}'),
                _ => false,
            };
            if lost {
                return Some(invalid_request(None, why));
            }
        }
        let id = match json::get(&message, "id") {
            None => None,
            Some(id @ (Json::String(_) | Json::Number(_))) => Some(id.clone()),
            Some(_) => return Some(invalid_request(None, "\"id\" must be a string or a number")),
        };
        let method = json::get(&message, "method");
        if method.is_none() && id.is_some() && (json::get(&message, "result").is_some() || json::get(&message, "error").is_some()) {
            return None; // a response; this server never sends requests
        }
        if json::get(&message, "jsonrpc").and_then(json::as_str) != Some("2.0") {
            return Some(invalid_request(id, "\"jsonrpc\" must be \"2.0\""));
        }
        let Some(method) = method.and_then(json::as_str) else {
            return Some(invalid_request(id, "\"method\" must be a string"));
        };
        // Notifications (no id) are never answered: initialized, cancelled,
        // progress and anything unknown. Requests run to completion one at a
        // time, so a cancellation always arrives too late to matter.
        let id = id?;
        if let Some(why) = refusal {
            return Some(invalid_request(Some(id), why));
        }
        let empty = Json::Object(Vec::new());
        let params = match json::get(&message, "params") {
            None | Some(Json::Null) => &empty,
            Some(p @ Json::Object(_)) => p,
            Some(_) => {
                return Some(error_response(
                    Some(id),
                    (INVALID_PARAMS, format!("Invalid params for {method}: 'params' must be an object"), None),
                ));
            }
        };
        Some(self.request(id, method, params))
    }

    fn request(&mut self, id: Json, method: &str, params: &Json) -> Json {
        if method == "initialize" {
            return self.initialize(id, params);
        }
        let requested = json::get(params, "_meta").and_then(|m| json::get(m, META_PROTOCOL_VERSION));
        let rev = match requested {
            Some(Json::String(v)) => match Rev::parse(v) {
                Some(rev) => rev,
                None => {
                    return error_response(
                        Some(id),
                        (
                            UNSUPPORTED_PROTOCOL_VERSION,
                            "Unsupported protocol version".to_string(),
                            Some(obj(vec![("supported", strs(SUPPORTED_PROTOCOL_VERSIONS.iter().copied())), ("requested", s(v))])),
                        ),
                    );
                }
            },
            Some(_) => {
                return error_response(
                    Some(id),
                    (INVALID_PARAMS, format!("Invalid params for {method}: _meta[\"{META_PROTOCOL_VERSION}\"] must be a string"), None),
                );
            }
            // server/discover belongs to the modern era even without _meta.
            None if method == "server/discover" => Rev::LATEST,
            // Legacy: the version initialize negotiated; lenient without one.
            None => self.legacy.unwrap_or(Rev::LATEST_LEGACY),
        };
        let outcome = match method {
            "server/discover" => Ok(self.discover()),
            "ping" => Ok(obj(Vec::new())),
            "tools/list" => self.list_tools(rev, params),
            "tools/call" => self.call_tool(rev, params),
            _ => Err((METHOD_NOT_FOUND, format!("Method not found: {method}"), None)),
        };
        match outcome {
            Ok(result) if rev.modern() || method == "server/discover" => {
                obj(vec![("jsonrpc", s("2.0")), ("id", id), ("result", self.modern_result(result))])
            }
            Ok(result) => obj(vec![("jsonrpc", s("2.0")), ("id", id), ("result", result)]),
            Err(failure) => error_response(Some(id), failure),
        }
    }

    /// Wrap a result for 2026-07-28: `resultType` first, `serverInfo` in `_meta`.
    fn modern_result(&self, result: Json) -> Json {
        let mut members = vec![("resultType".to_string(), s("complete"))];
        if let Json::Object(rest) = result {
            members.extend(rest);
        }
        members.push(("_meta".to_string(), obj(vec![(META_SERVER_INFO, self.server_info(Rev::LATEST))])));
        Json::Object(members)
    }

    fn server_info(&self, rev: Rev) -> Json {
        let mut info = vec![("name", s(&self.name))];
        if rev >= Rev::V2025_06_18 {
            if let Some(title) = &self.title {
                info.push(("title", s(title)));
            }
        }
        info.push(("version", s(&self.version)));
        obj(info)
    }

    fn capabilities() -> Json {
        obj(vec![("tools", obj(Vec::new()))])
    }

    /// Legacy handshake: echo a supported version, otherwise offer 2025-11-25.
    fn initialize(&mut self, id: Json, params: &Json) -> Json {
        let rev = json::get(params, "protocolVersion")
            .and_then(json::as_str)
            .and_then(Rev::parse)
            .filter(|rev| !rev.modern())
            .unwrap_or(Rev::LATEST_LEGACY);
        self.legacy = Some(rev);
        let mut result = vec![
            ("protocolVersion", s(rev.as_str())),
            ("capabilities", Self::capabilities()),
            ("serverInfo", self.server_info(rev)),
        ];
        if let Some(text) = &self.instructions {
            result.push(("instructions", s(text)));
        }
        obj(vec![("jsonrpc", s("2.0")), ("id", id), ("result", obj(result))])
    }

    fn discover(&self) -> Json {
        let mut result = vec![
            ("supportedVersions", strs(SUPPORTED_PROTOCOL_VERSIONS.iter().copied())),
            ("capabilities", Self::capabilities()),
        ];
        if let Some(text) = &self.instructions {
            result.push(("instructions", s(text)));
        }
        result.push(("ttlMs", n(self.ttl_ms)));
        result.push(("cacheScope", s("public")));
        obj(result)
    }

    fn list_tools(&self, rev: Rev, params: &Json) -> Result<Json, Failure> {
        match json::get(params, "cursor") {
            None | Some(Json::Null) => {}
            Some(_) => {
                return Err((
                    INVALID_PARAMS,
                    "Invalid params for tools/list: unknown cursor (every tool is returned on the first page)".to_string(),
                    None,
                ));
            }
        }
        let mut result = vec![("tools", Json::Array(self.tools.iter().map(|t| tool_json(t, rev)).collect()))];
        if rev.modern() {
            result.push(("ttlMs", n(self.ttl_ms)));
            result.push(("cacheScope", s("public")));
        }
        Ok(obj(result))
    }

    fn call_tool(&self, rev: Rev, params: &Json) -> Result<Json, Failure> {
        let bad = |why: &str| (INVALID_PARAMS, format!("Invalid params for tools/call: {why}"), None);
        let name = match json::get(params, "name") {
            Some(Json::String(name)) => name.as_str(),
            Some(_) => return Err(bad("'name' must be a string")),
            None => return Err(bad("'name' is required")),
        };
        let empty = Json::Object(Vec::new());
        let arguments = match json::get(params, "arguments") {
            None | Some(Json::Null) => &empty,
            Some(a @ Json::Object(_)) => a,
            Some(_) => return Err(bad("'arguments' must be an object")),
        };
        match self.run(name, arguments) {
            Run::Done(result) => Ok(call_result_json(&result, rev)),
            Run::Unknown => Err((
                INVALID_PARAMS,
                format!("Unknown tool: {name}"),
                Some(obj(vec![("available", strs(self.tools.iter().map(|t| t.name.as_str())))])),
            )),
            Run::Internal(message) => Err((INTERNAL_ERROR, format!("Internal error: {message}"), None)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revisions_round_trip_and_match_the_public_list() {
        let all = [Rev::V2026_07_28, Rev::V2025_11_25, Rev::V2025_06_18, Rev::V2025_03_26, Rev::V2024_11_05];
        let names: Vec<&str> = all.iter().map(|r| r.as_str()).collect();
        assert_eq!(names, SUPPORTED_PROTOCOL_VERSIONS);
        for rev in all {
            assert_eq!(Rev::parse(rev.as_str()), Some(rev));
        }
        assert_eq!(Rev::parse("2025-11-26"), None);
        assert!(Rev::V2026_07_28.modern() && !Rev::V2025_11_25.modern());
        assert_eq!(crate::LATEST_PROTOCOL_VERSION, Rev::LATEST.as_str());
    }

    fn read_all(input: &[u8], limit: usize) -> Vec<Result<String, &'static str>> {
        let mut reader = io::BufReader::with_capacity(3, input); // tiny buffer: lines span many fill_buf calls
        let mut out = Vec::new();
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match read_line(&mut reader, &mut buf, limit).unwrap() {
                Line::Eof => return out,
                Line::TooLarge => out.push(Err("too large")),
                Line::Message => out.push(Ok(String::from_utf8(buf.clone()).unwrap())),
            }
        }
    }

    #[test]
    fn line_reader_limits_and_terminators() {
        let got = read_all(b"abc\nabcdef\r\nabcdefg\nab\r\nlast", 6);
        assert_eq!(
            got,
            vec![Ok("abc\n".into()), Ok("abcdef\r\n".into()), Err("too large"), Ok("ab\r\n".into()), Ok("last".into())]
        );
        assert!(read_all(b"", 6).is_empty());
        assert_eq!(read_all(b"\n", 6), vec![Ok("\n".into())]);
        // A huge line is skipped without being kept in memory, and the next line still parses.
        let mut big = vec![b'x'; 100_000];
        big.extend_from_slice(b"\nok\n");
        assert_eq!(read_all(&big, 10), vec![Err("too large"), Ok("ok\n".into())]);
    }
}
