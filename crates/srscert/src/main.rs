//! `srscert check FILE...`  verify termination certificates and print what they prove.
//! `srscert system CLAIM`    print the rules a claim names (e.g. `srscert system avoid 3 Todd 1`).
use std::process::ExitCode;

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
srscert - check termination certificates for string rewriting systems
(Collatz-type maps) and print what they prove.

usage:
  srscert check FILE...             verify certificates, one line per FILE
  srscert graph C|T|S K CLASSES     prove the residue classes CLASSES (mod 2^K)
                                    reach 1 under the map, by the SCC argument
  srscert system T|S|avoid K KIND   print the rules a claim names
                                    (e.g. srscert system avoid 3 Todd)

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 every certificate checks (check) or the claim is proved
(graph) or printed (system), 1 a certificate fails or a claim is not
decided, 2 usage or I/O error
";

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = cli::args().skip(1).collect();
    if args.is_empty() {
        cli::usage_error("missing command");
    }
    for a in &args {
        cli::reject_option(a);
    }
    match args.first().map(String::as_str) {
        Some("check") if args.len() > 1 => {
            let mut bad = 0;
            for path in &args[1..] {
                let text = match std::fs::read_to_string(path) {
                    Ok(t) => t,
                    Err(e) => {
                        println!("FAIL {path}: {e}");
                        bad += 1;
                        continue;
                    }
                };
                match srscert::check(&text) {
                    Ok(r) => println!(
                        "OK   {path} ({} rules, {} steps)\n     {}",
                        r.rules, r.steps, r.statement
                    ),
                    Err(e) => {
                        println!("FAIL {path}: {e}");
                        bad += 1;
                    }
                }
            }
            if bad == 0 {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Some("graph") if args.len() > 3 => {
            // srscert graph MAP K CLASS[,CLASS...]   e.g. srscert graph C 4 6
            let map = match srscert::graph::MapName::parse(&args[1]) {
                Some(m) => m,
                None => {
                    eprintln!("map must be C, T or S");
                    return ExitCode::from(2);
                }
            };
            let k: u32 = args[2].parse().unwrap_or(0);
            let classes: Result<Vec<u64>, _> =
                args[3].split(',').map(|t| t.parse::<u64>()).collect();
            let classes = match classes {
                Ok(c) => c,
                Err(_) => {
                    eprintln!("bad class list");
                    return ExitCode::from(2);
                }
            };
            match srscert::graph::prove(map, k, &classes) {
                Ok(p) => {
                    println!("PROVED {}", p.statement);
                    for s in &p.sccs {
                        println!("  scc {:?}: {} (N1 = {})", s.vertices, s.kind, s.n1);
                    }
                    println!("  every n < {} checked to reach 1", p.bound);
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    println!("NOT DECIDED {}: {}", args[1..].join(" "), e);
                    ExitCode::FAILURE
                }
            }
        }
        Some("system") if args.len() > 1 => {
            let claim = args[1..].join(" ");
            let mut cert = srscert::Certificate::default();
            // build the expected rule list by asking check_claim on an empty certificate is not
            // possible; rebuild directly instead
            let mut it = claim.split_whitespace();
            let rules = match it.next() {
                Some("T") => srscert::collatz::system_t(),
                Some("S") => srscert::collatz::system_s(),
                Some("avoid") => {
                    let k: u32 = it.next().and_then(|t| t.parse().ok()).unwrap_or(3);
                    let kind = match it.next() {
                        Some("C") => srscert::collatz::SplitKind::C,
                        Some("Ceven") => srscert::collatz::SplitKind::CEven,
                        _ => srscert::collatz::SplitKind::TOdd,
                    };
                    srscert::collatz::split_rules(kind, k)
                        .map(|v| v.into_iter().map(|(_, r, _)| r).collect())
                }
                _ => Err("usage: srscert system T | S | avoid K C|Ceven|Todd".to_string()),
            };
            match rules {
                Ok(rs) => {
                    for r in &rs {
                        println!("{}", r.text());
                    }
                    cert.rules = rs;
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
            }
        }
        Some(cmd @ ("check" | "graph" | "system")) => cli::usage_error(format_args!("{cmd}: missing arguments")),
        Some(cmd) => cli::usage_error(format_args!("unknown command '{cmd}'")),
        None => cli::usage_error("missing command"),
    }
}
