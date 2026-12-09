// Rust: unicode-segmentation graphemes(true).
use std::io::{BufRead, Write};
use unicode_segmentation::UnicodeSegmentation;
fn main() {
    let out = std::io::stdout();
    let mut w = std::io::BufWriter::new(out.lock());
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        let line = line.trim();
        if line.is_empty() { continue; }
        let s: String = line.split(' ').map(|h| char::from_u32(u32::from_str_radix(h, 16).unwrap()).unwrap()).collect();
        let v: Vec<String> = s.graphemes(true).map(|g| g.chars().count().to_string()).collect();
        writeln!(w, "{}", v.join(" ")).unwrap();
    }
}
