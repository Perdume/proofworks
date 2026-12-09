//! Tiny CLI around the `shlex` crate.
//!
//!   shlex split            read a command line from stdin, print one word per line
//!   shlex join ARG...       shell-quote and join the arguments into one line
//!   shlex quote ARG         shell-quote a single argument

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
shlex - POSIX shell word splitting and quoting, matching Python shlex

usage:
  shlex split [LINE]       split a command line into words, one per output line
  shlex join [--] ARG...   shell-quote each ARG and join them with spaces
  shlex quote [--] ARG     shell-quote a single argument

split reads LINE from standard input when it is not given. Put '--' before
an ARG that starts with '--' or is -h, -V.

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 success, 1 the line does not split (unclosed quote, trailing
escape), 2 usage or I/O error
";

fn main() {
    cli::std_flags(USAGE);
    let args = cli::operands(std::env::args().skip(1).collect());
    let Some(mode) = args.first() else {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing command (split, join or quote)")
    };
    let rest = &args[1..];

    match mode.as_str() {
        "split" => {
            let s = match rest {
                [line] => line.clone(),
                [] => cli::read_stdin_text(USAGE),
                _ => cli::usage_error("split takes one LINE (quote it)"),
            };
            match shlex::split(&s) {
                Ok(words) => {
                    for w in words {
                        println!("{w}");
                    }
                }
                Err(e) => {
                    eprintln!("shlex: {e:?}");
                    std::process::exit(cli::EXIT_FAIL);
                }
            }
        }
        "join" => println!("{}", shlex::join(rest)),
        "quote" => match rest {
            [a] => println!("{}", shlex::quote(a)),
            [] => println!("''"),
            _ => cli::usage_error("quote takes one ARG (use join for several)"),
        },
        m => cli::usage_error(format_args!("unknown command '{m}'")),
    }
}
