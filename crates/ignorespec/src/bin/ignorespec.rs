use ignorespec::case::Case;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("conform") => {
            let mut bad = 0usize;
            let mut n = 0usize;
            for f in &args[1..] {
                let text = std::fs::read_to_string(f).expect("read");
                let cases = Case::parse_many(&text).expect("parse");
                for c in &cases {
                    n += 1;
                    let errs = c.check();
                    if !errs.is_empty() {
                        bad += 1;
                        for e in errs.iter().take(5) {
                            println!("{e}");
                        }
                    }
                }
            }
            println!("cases {n}, mismatching {bad}");
            if bad == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE }
        }
        _ => ExitCode::from(2),
    }
}
