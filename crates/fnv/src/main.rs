//! Tiny CLI: hash stdin with FNV and print the hash in hex.
//!
//!   fnv [variant] [bits]
//!     variant: 1 | 1a      (default 1a)
//!     bits:    32 | 64 | 128  (default 64)

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
fnv - FNV-1 and FNV-1a hashes (32, 64, 128 bit), byte-exact with Go hash/fnv

usage:
  fnv [1|1a] [32|64|128]

Hashes all bytes of standard input and prints the hash in hex.
The defaults are 1a and 64.

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 success, 2 usage or I/O error
";

fn main() {
    cli::std_flags(USAGE);
    let args = cli::operands(std::env::args().skip(1).collect());
    if args.len() > 2 {
        cli::usage_error("too many arguments");
    }
    let variant = args.first().map_or("1a", String::as_str);
    let bits = args.get(1).map_or("64", String::as_str);
    if !matches!(variant, "1" | "1a") {
        cli::usage_error(format_args!("unknown variant '{variant}' (want 1 or 1a)"));
    }
    if !matches!(bits, "32" | "64" | "128") {
        cli::usage_error(format_args!("unknown width '{bits}' (want 32, 64 or 128)"));
    }

    let data = cli::read_stdin(USAGE);
    let out = match (variant, bits) {
        ("1", "32") => format!("{:08x}", fnv::fnv1_32(&data)),
        ("1a", "32") => format!("{:08x}", fnv::fnv1a_32(&data)),
        ("1", "64") => format!("{:016x}", fnv::fnv1_64(&data)),
        ("1a", "64") => format!("{:016x}", fnv::fnv1a_64(&data)),
        ("1", _) => format!("{:032x}", fnv::fnv1_128(&data)),
        _ => format!("{:032x}", fnv::fnv1a_128(&data)),
    };
    println!("{out}");
}
