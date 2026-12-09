//! For each hex document: `<rule ids>\t<hex of fixed source>` (research aid
//! for measuring lint precision/recall against other parsers).
use std::io::{BufRead, Write};

fn main() {
    let mut w = std::io::BufWriter::new(std::io::stdout());
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        let src: Vec<u8> = (0..line.len() / 2)
            .map(|i| u8::from_str_radix(&line[2 * i..2 * i + 2], 16).unwrap())
            .collect();
        let ids: Vec<&str> = hclguard::lint::lint(&src)
            .iter()
            .map(|f| f.rule.id())
            .collect();
        let fixed = hclguard::lint::fix(&src).source;
        let hex: String = fixed.iter().map(|b| format!("{b:02x}")).collect();
        writeln!(w, "{}\t{}", ids.join(","), hex).unwrap();
    }
}
