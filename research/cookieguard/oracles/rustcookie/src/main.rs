//! cookie 0.18.1 `Cookie::split_parse` (actix-web, axum-extra, Rocket use the
//! cookie crate) on one Cookie header per input line (hex). The crate takes
//! `&str`, so a header that is not UTF-8 never reaches it.
use std::io::{BufRead, Write};

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn main() {
    let stdin = std::io::stdin();
    let mut out = std::io::BufWriter::new(std::io::stdout());
    for line in stdin.lock().lines() {
        let line = line.unwrap();
        let b: Vec<u8> = (0..line.len()).step_by(2).map(|i| u8::from_str_radix(&line[i..i + 2], 16).unwrap()).collect();
        match String::from_utf8(b) {
            Err(_) => writeln!(out, "{{\"err\":\"utf8\"}}").unwrap(),
            Ok(s) => {
                let pairs: Vec<String> = cookie::Cookie::split_parse(s.as_str())
                    .filter_map(Result::ok)
                    .map(|c| format!("[\"{}\",\"{}\"]", hex(c.name().as_bytes()), hex(c.value().as_bytes())))
                    .collect();
                writeln!(out, "{{\"ok\":[{}]}}", pairs.join(",")).unwrap();
            }
        }
    }
}
