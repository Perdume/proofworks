//! Tiny CLI around the `shlex` crate.
//!
//!   shlex split            read a command line from stdin, print one word per line
//!   shlex join ARG...       shell-quote and join the arguments into one line
//!   shlex quote ARG         shell-quote a single argument

use std::io::{self, Read};

fn main() {
    let mut args = std::env::args().skip(1);
    let mode = args.next().unwrap_or_default();

    match mode.as_str() {
        "split" => {
            let mut s = String::new();
            if io::stdin().read_to_string(&mut s).is_err() {
                eprintln!("shlex: could not read stdin");
                std::process::exit(2);
            }
            match shlex::split(&s) {
                Ok(words) => {
                    for w in words {
                        println!("{w}");
                    }
                }
                Err(e) => {
                    eprintln!("shlex: {e:?}");
                    std::process::exit(1);
                }
            }
        }
        "join" => {
            let rest: Vec<String> = args.collect();
            println!("{}", shlex::join(&rest));
        }
        "quote" => match args.next() {
            Some(a) => println!("{}", shlex::quote(&a)),
            None => println!("''"),
        },
        _ => {
            eprintln!("usage: shlex <split|join ARG...|quote ARG>");
            std::process::exit(2);
        }
    }
}
