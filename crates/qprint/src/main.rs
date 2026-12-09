//! `qprint` CLI: quoted-printable encode/decode of stdin (raw bytes).
//!
//! Usage:
//!   qprint enc           encode stdin (text mode, quotetabs=off)
//!   qprint enc-tabs      encode, quoting spaces and tabs
//!   qprint enc-header    encode in RFC 2047 "Q" header mode (space -> _)
//!   qprint enc-binary    encode in binary mode (\r and \n encoded)
//!   qprint dec           decode stdin
//!   qprint dec-header    decode in header mode (_ -> space)
use std::io::{self, Read, Write};

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
    let mut data = Vec::new();
    if io::stdin().read_to_end(&mut data).is_err() {
        std::process::exit(1);
    }
    let out = match mode.as_str() {
        "enc" => qprint::encode(&data, false, true, false),
        "enc-tabs" => qprint::encode(&data, true, true, false),
        "enc-header" => qprint::encode(&data, false, true, true),
        "enc-binary" => qprint::encode(&data, false, false, false),
        "dec" => qprint::decode(&data, false),
        "dec-header" => qprint::decode(&data, true),
        _ => {
            eprintln!("usage: qprint <enc|enc-tabs|enc-header|enc-binary|dec|dec-header>  (bytes on stdin)");
            std::process::exit(2);
        }
    };
    let _ = io::stdout().lock().write_all(&out);
}
