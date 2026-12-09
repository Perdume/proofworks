//! `jcs` CLI: read a JSON document from the argument (or stdin) and print its
//! RFC 8785 canonical form. Exit 0 on success, 1 on a parse error, 2 on usage.

use std::io::Read;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let input = if args.len() == 2 {
        args[1].clone()
    } else if args.len() == 1 {
        let mut s = String::new();
        if std::io::stdin().read_to_string(&mut s).is_err() {
            eprintln!("failed to read stdin");
            return ExitCode::from(2);
        }
        s
    } else {
        eprintln!("usage: jcs '<json>'   (or pipe JSON on stdin)");
        return ExitCode::from(2);
    };
    match jcs::canonicalize(&input) {
        Ok(s) => {
            println!("{s}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("parse error: {e:?}");
            ExitCode::from(1)
        }
    }
}
