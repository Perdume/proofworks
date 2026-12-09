//! A small MCP server over stdio, built on mcpserve:
//!
//!     cargo run -p mcpserve --example demo
//!
//! Its tools (add, echo, delete_note, boom, bad_output) exercise every path of
//! the server; the stdio tests and the SDK interop harness drive this binary.

#[path = "../tests/common/demo.rs"]
mod demo;

fn main() {
    if let Err(e) = demo::server().serve_stdio() {
        eprintln!("mcpserve-demo: {e}");
        std::process::exit(1);
    }
}
