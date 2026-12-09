//! `checksum` CLI: read all of stdin as raw bytes and print checksums.
//!
//! Usage:
//!   checksum            all four, as `crc32=.. crc32c=.. adler32=.. crc64xz=..`
//!   checksum crc32      just CRC-32    (hex)
//!   checksum crc32c     just CRC-32C   (hex)
//!   checksum adler32    just Adler-32  (hex)
//!   checksum crc64xz    just CRC-64/XZ (hex)
use std::io::{self, Write};

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "\
checksum - CRC-32, CRC-32C, Adler-32 and CRC-64/XZ, matching zlib and Go hash/*

usage:
  checksum [all]      all four, as crc32=.. crc32c=.. adler32=.. crc64xz=..
  checksum crc32      CRC-32 (IEEE) in hex
  checksum crc32c     CRC-32C (Castagnoli) in hex
  checksum adler32    Adler-32 in hex
  checksum crc64xz    CRC-64/XZ in hex

The checksum covers all bytes of standard input.

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 success, 2 usage or I/O error
";

fn main() {
    cli::std_flags(USAGE);
    let args = cli::operands(std::env::args().skip(1).collect());
    let which = match args.as_slice() {
        [] => "all".to_string(),
        [w] if matches!(w.as_str(), "all" | "crc32" | "crc32c" | "adler32" | "crc64xz") => w.clone(),
        [w] => cli::usage_error(format_args!("unknown checksum '{w}'")),
        _ => cli::usage_error("too many arguments"),
    };
    let data = cli::read_stdin(USAGE);
    let line = match which.as_str() {
        "crc32" => format!("{:08x}", checksum::crc32(&data)),
        "crc32c" => format!("{:08x}", checksum::crc32c(&data)),
        "adler32" => format!("{:08x}", checksum::adler32(&data)),
        "crc64xz" => format!("{:016x}", checksum::crc64_xz(&data)),
        _ => format!(
            "crc32={:08x} crc32c={:08x} adler32={:08x} crc64xz={:016x}",
            checksum::crc32(&data),
            checksum::crc32c(&data),
            checksum::adler32(&data),
            checksum::crc64_xz(&data),
        ),
    };
    let _ = writeln!(io::stdout().lock(), "{line}");
}
