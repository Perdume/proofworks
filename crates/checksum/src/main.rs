//! `checksum` CLI: read all of stdin as raw bytes and print checksums.
//!
//! Usage:
//!   checksum            all four, as `crc32=.. crc32c=.. adler32=.. crc64xz=..`
//!   checksum crc32      just CRC-32    (hex)
//!   checksum crc32c     just CRC-32C   (hex)
//!   checksum adler32    just Adler-32  (hex)
//!   checksum crc64xz    just CRC-64/XZ (hex)
use std::io::{self, Read, Write};

fn main() {
    let which = std::env::args().nth(1).unwrap_or_default();
    let mut data = Vec::new();
    if io::stdin().read_to_end(&mut data).is_err() {
        std::process::exit(1);
    }
    let out = io::stdout();
    let mut out = out.lock();
    let line = match which.as_str() {
        "" | "all" => format!(
            "crc32={:08x} crc32c={:08x} adler32={:08x} crc64xz={:016x}",
            checksum::crc32(&data),
            checksum::crc32c(&data),
            checksum::adler32(&data),
            checksum::crc64_xz(&data),
        ),
        "crc32" => format!("{:08x}", checksum::crc32(&data)),
        "crc32c" => format!("{:08x}", checksum::crc32c(&data)),
        "adler32" => format!("{:08x}", checksum::adler32(&data)),
        "crc64xz" => format!("{:016x}", checksum::crc64_xz(&data)),
        _ => {
            eprintln!("usage: checksum [crc32|crc32c|adler32|crc64xz]  (bytes on stdin)");
            std::process::exit(2);
        }
    };
    let _ = writeln!(out, "{line}");
}
