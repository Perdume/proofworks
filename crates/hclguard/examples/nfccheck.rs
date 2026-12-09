//! Rust side of research/hclguard/oracle/nfco.go.txt: hex in, hex of NFC out.
use std::io::{BufRead, Write};

fn main() {
    let stdin = std::io::stdin();
    let mut w = std::io::BufWriter::new(std::io::stdout());
    for line in stdin.lock().lines() {
        let l = line.unwrap();
        let l = l.trim();
        let b: Vec<u8> = (0..l.len() / 2)
            .map(|i| u8::from_str_radix(&l[2 * i..2 * i + 2], 16).unwrap())
            .collect();
        let out = hclguard::nfc::nfc(&b);
        let h: String = out.iter().map(|b| format!("{:02x}", b)).collect();
        writeln!(w, "{}", h).unwrap();
    }
}
