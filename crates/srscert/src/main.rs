//! `srscert check FILE...`  verify termination certificates and print what they prove.
//! `srscert system CLAIM`    print the rules a claim names (e.g. `srscert system avoid 3 Todd 1`).
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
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
                    Ok(r) => println!("OK   {path} ({} rules, {} steps)\n     {}", r.rules, r.steps, r.statement),
                    Err(e) => {
                        println!("FAIL {path}: {e}");
                        bad += 1;
                    }
                }
            }
            if bad == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE }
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
                    srscert::collatz::split_rules(kind, k).map(|v| v.into_iter().map(|(_, r, _)| r).collect())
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
        _ => {
            eprintln!("usage: srscert check FILE... | srscert system T|S|avoid K KIND");
            ExitCode::from(2)
        }
    }
}
