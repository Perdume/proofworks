//! The `devfacts` command: serve the MCP server over stdio, list its tools,
//! or call one tool with JSON arguments.

#![forbid(unsafe_code)]

use mcpserve::{CallError, Json};
use std::io::{self, IsTerminal, Read, Write};
use std::process::ExitCode;

const USAGE: &str = "\
devfacts: what git, GitHub, EditorConfig, robots.txt readers, cron, npm, Kubernetes, Chrome's CORS and Content-Security-Policy checks, HTTP caches, date libraries, URL resolvers, pip's dependency specifiers and wheel tags, text-length limits, Docker Compose and glob matchers actually do, as an MCP server

Usage:
  devfacts mcp                     serve MCP over stdin/stdout (one JSON-RPC message per line)
  devfacts tools                   list the tools, one per line: name and title
  devfacts tools --json            the tool definitions, as tools/list returns them
  devfacts call [--summary] <tool> [JSON|-]
                                   call one tool; arguments as a JSON object (default {}),
                                   '-' reads them from standard input. Prints the
                                   structured result as one JSON line, or with
                                   --summary the one-sentence summary.
  devfacts --help | --version

Exit status: 0 success, 1 the tool reported an error, 2 usage error.

Register with Claude Code:
  claude mcp add devfacts -- devfacts mcp
";

fn usage_error(message: &str) -> ExitCode {
    eprintln!("devfacts: {message}\nTry 'devfacts --help'.");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("devfacts {}", devfacts::VERSION);
        return ExitCode::SUCCESS;
    }
    let Some((command, rest)) = args.split_first() else {
        return usage_error("missing command (mcp, tools or call)");
    };
    match command.as_str() {
        "mcp" => {
            if let Some(extra) = rest.first() {
                return usage_error(&format!("mcp takes no arguments, got '{extra}'"));
            }
            let mut server = devfacts::server();
            let stdin = io::stdin();
            let stdout = io::stdout();
            match server.serve(stdin.lock(), stdout.lock()) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("devfacts: {e}");
                    ExitCode::from(1)
                }
            }
        }
        "tools" => tools(rest),
        "call" => call(rest),
        other => usage_error(&format!("unknown command '{other}'")),
    }
}

fn tools(rest: &[String]) -> ExitCode {
    let json = match rest {
        [] => false,
        [flag] if flag == "--json" => true,
        [other, ..] => return usage_error(&format!("tools: unknown argument '{other}'")),
    };
    let server = devfacts::server();
    let mut out = String::new();
    if json {
        out.push_str(&mcpserve::json::to_string(&server.tool_definitions()));
        out.push('\n');
    } else {
        let width = server.tools().iter().map(|t| t.name.len()).max().unwrap_or(0);
        for t in server.tools() {
            out.push_str(&format!("{:width$}  {}\n", t.name, t.title));
        }
    }
    write_out(&out)
}

fn call(rest: &[String]) -> ExitCode {
    let (summary_only, rest) = match rest.split_first() {
        Some((flag, tail)) if flag == "--summary" => (true, tail),
        _ => (false, rest),
    };
    if let Some(flag) = rest.iter().find(|a| a.starts_with("--")) {
        return usage_error(&format!("call: unknown option '{flag}'"));
    }
    let (name, text) = match rest {
        [] => return usage_error("call: missing tool name (see 'devfacts tools')"),
        [name] => (name, "{}".to_string()),
        [name, arg] if arg == "-" => {
            if io::stdin().is_terminal() {
                return usage_error("call: '-' reads the arguments from standard input, which is a terminal");
            }
            let mut buf = String::new();
            if let Err(e) = io::stdin().read_to_string(&mut buf) {
                return usage_error(&format!("call: cannot read standard input: {e}"));
            }
            (name, buf)
        }
        [name, arg] => (name, arg.clone()),
        [_, _, extra, ..] => return usage_error(&format!("call: unexpected argument '{extra}'")),
    };
    let arguments = match jcs::parse(text.trim()) {
        Ok(v @ Json::Object(_)) => v,
        Ok(_) => return usage_error("call: the arguments must be a JSON object"),
        Err(_) => return usage_error("call: the arguments are not valid JSON"),
    };
    let server = devfacts::server();
    match server.call(name, &arguments) {
        Ok(result) if result.is_error && summary_only => {
            eprintln!("devfacts: {}", result.summary);
            ExitCode::from(1)
        }
        Ok(result) if summary_only => write_out(&format!("{}\n", result.summary)),
        Ok(result) if result.is_error => {
            let line = Json::Object(vec![("error".to_string(), Json::String(result.summary))]);
            if write(&format!("{}\n", mcpserve::json::to_string(&line))) {
                ExitCode::from(1)
            } else {
                ExitCode::from(2)
            }
        }
        Ok(result) => {
            let value = result.structured.unwrap_or(Json::Object(Vec::new()));
            write_out(&format!("{}\n", mcpserve::json::to_string(&value)))
        }
        Err(CallError::UnknownTool(t)) => usage_error(&format!("call: unknown tool '{t}' (see 'devfacts tools')")),
        #[allow(unreachable_patterns)]
        Err(_) => usage_error(&format!("call: cannot call '{name}'")),
    }
}

fn write_out(text: &str) -> ExitCode {
    if write(text) { ExitCode::SUCCESS } else { ExitCode::from(2) }
}

/// Write to standard output; false (after a message) when that fails. A
/// closed pipe (`devfacts tools | head -1`) is not a failure.
fn write(text: &str) -> bool {
    let mut out = io::stdout().lock();
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Ok(()) => true,
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => true,
        Err(e) => {
            eprintln!("devfacts: {e}");
            false
        }
    }
}
