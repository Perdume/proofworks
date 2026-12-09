//! STAND-IN CLI until B2's main.rs lands: `devfacts call <tool> JSON`, `devfacts mcp`.
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut server = devfacts::server();
    match args.first().map(String::as_str) {
        Some("mcp") => {
            let _ = server.serve_stdio();
            ExitCode::SUCCESS
        }
        Some("call") if args.len() == 3 || (args.len() == 4 && args[1] == "--summary") => {
            let summary_only = args.len() == 4;
            let args: Vec<String> = args.iter().filter(|a| *a != "--summary").cloned().collect();
            let a = match mcpserve::json::parse(&args[2]) {
                Ok(a) => a,
                Err(e) => {
                    eprintln!("devfacts: arguments are not JSON: {e}");
                    return ExitCode::from(2);
                }
            };
            match server.call(&args[1], &a) {
                Ok(r) if summary_only => {
                    println!("{}", r.summary);
                    if r.is_error { ExitCode::from(1) } else { ExitCode::SUCCESS }
                }
                Ok(r) => {
                    match &r.structured {
                        Some(s) => println!("{}", mcpserve::json::to_string(s)),
                        None => println!("{}", r.summary),
                    }
                    if r.is_error { ExitCode::from(1) } else { ExitCode::SUCCESS }
                }
                Err(e) => {
                    eprintln!("devfacts: {e}");
                    ExitCode::from(2)
                }
            }
        }
        _ => {
            eprintln!("usage: devfacts mcp | devfacts call <tool> <JSON>");
            ExitCode::from(2)
        }
    }
}
