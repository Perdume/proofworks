#![allow(dead_code)]

pub mod demo;
pub mod specschema;

use mcpserve::json::{self, Json};
use mcpserve::Server;

/// Parse JSON test input (panics with the text on error).
pub fn j(text: &str) -> Json {
    json::parse(text).unwrap_or_else(|e| panic!("{e}: {text}"))
}

/// Send one line and parse the reply (panics when there is none).
pub fn send(server: &mut Server, line: &str) -> Json {
    let reply = server.handle(line).unwrap_or_else(|| panic!("no reply to {line}"));
    assert!(!reply.contains('\n'), "reply spans lines: {reply}");
    j(&reply)
}

/// A request line: `params` is JSON text (`""` for none).
pub fn request(id: u64, method: &str, params: &str) -> String {
    if params.is_empty() {
        format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"{method}"}}"#)
    } else {
        format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"{method}","params":{params}}}"#)
    }
}

/// `params._meta` declaring the modern protocol version.
pub const MODERN_META: &str = r#""_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientInfo":{"name":"test","version":"1"},"io.modelcontextprotocol/clientCapabilities":{}}"#;

/// A modern request: `extra` is more params members (`""` for none).
pub fn modern(id: u64, method: &str, extra: &str) -> String {
    let params = if extra.is_empty() { format!("{{{MODERN_META}}}") } else { format!("{{{MODERN_META},{extra}}}") };
    request(id, method, &params)
}

/// `result` of a success response (panics on an error response).
pub fn result(reply: &Json) -> &Json {
    json::get(reply, "result").unwrap_or_else(|| panic!("not a result: {}", json::to_string(reply)))
}

/// `error` of an error response (panics on a success response).
pub fn error(reply: &Json) -> &Json {
    json::get(reply, "error").unwrap_or_else(|| panic!("not an error: {}", json::to_string(reply)))
}

pub fn code(reply: &Json) -> i64 {
    json::as_i64(json::get(error(reply), "code").unwrap()).unwrap()
}

pub fn message(reply: &Json) -> String {
    json::as_str(json::get(error(reply), "message").unwrap()).unwrap().to_string()
}

/// Sorted member names of an object.
pub fn keys(value: &Json) -> Vec<String> {
    let mut k: Vec<String> = json::as_object(value).expect("object").iter().map(|(k, _)| k.clone()).collect();
    k.sort();
    k
}

/// `value` with the member at `path` removed (no-op when absent).
pub fn without(value: &Json, path: &[&str]) -> Json {
    let mut out = value.clone();
    remove(&mut out, path);
    out
}

fn remove(value: &mut Json, path: &[&str]) {
    if let Json::Object(members) = value {
        if path.len() == 1 {
            members.retain(|(k, _)| k != path[0]);
        } else if let Some((_, child)) = members.iter_mut().find(|(k, _)| k == path[0]) {
            remove(child, &path[1..]);
        }
    }
}

/// `value` with the member at `path` set to `new` (parents must exist).
pub fn with(value: &Json, path: &[&str], new: Json) -> Json {
    let mut out = value.clone();
    set(&mut out, path, new);
    out
}

fn set(value: &mut Json, path: &[&str], new: Json) {
    if let Json::Object(members) = value {
        if path.len() == 1 {
            match members.iter_mut().find(|(k, _)| k == path[0]) {
                Some(slot) => slot.1 = new,
                None => members.push((path[0].to_string(), new)),
            }
        } else if let Some((_, child)) = members.iter_mut().find(|(k, _)| k == path[0]) {
            set(child, &path[1..], new);
        }
    }
}
