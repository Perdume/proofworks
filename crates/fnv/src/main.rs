//! Tiny CLI: hash stdin with FNV and print the hash in hex.
//!
//!   fnv [variant] [bits]
//!     variant: 1 | 1a      (default 1a)
//!     bits:    32 | 64 | 128  (default 64)

use std::io::{self, Read};

fn main() {
    let mut args = std::env::args().skip(1);
    let variant = args.next().unwrap_or_else(|| "1a".to_string());
    let bits = args.next().unwrap_or_else(|| "64".to_string());

    let mut data = Vec::new();
    if io::stdin().read_to_end(&mut data).is_err() {
        eprintln!("fnv: could not read stdin");
        std::process::exit(2);
    }

    let out = match (variant.as_str(), bits.as_str()) {
        ("1", "32") => format!("{:08x}", fnv::fnv1_32(&data)),
        ("1a", "32") => format!("{:08x}", fnv::fnv1a_32(&data)),
        ("1", "64") => format!("{:016x}", fnv::fnv1_64(&data)),
        ("1a", "64") => format!("{:016x}", fnv::fnv1a_64(&data)),
        ("1", "128") => format!("{:032x}", fnv::fnv1_128(&data)),
        ("1a", "128") => format!("{:032x}", fnv::fnv1a_128(&data)),
        _ => {
            eprintln!("usage: fnv [1|1a] [32|64|128]   (bytes on stdin)");
            std::process::exit(2);
        }
    };
    println!("{out}");
}
