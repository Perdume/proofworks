//! Run the six models over files and print one JSON line per file, in the oracles' format,
//! for comparison with research/dotenv-canon/run.py.
//!
//!     cargo run -q --release --example models < paths.txt
use dotenv_canon::{Dialect, Loaded, Loader};
use std::io::{BufRead, Write};

fn esc(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 || c == '\u{7f}' || c == '\u{2028}' || c == '\u{2029}' => {
                o.push_str(&format!("\\u{:04x}", c as u32))
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn obj(l: &Loaded) -> String {
    let m: Vec<String> = l.vars.iter().map(|(k, v)| format!("{}:{}", esc(k), esc(v))).collect();
    let m = format!("{{{}}}", m.join(","));
    match l.error {
        None => format!("{{\"ok\":{m}}}"),
        Some(_) => format!("{{\"err\":\"x\",\"partial\":{m}}}"),
    }
}

fn main() {
    let out = std::io::stdout();
    let mut w = std::io::BufWriter::new(out.lock());
    let mut loader = Loader::new();
    for line in std::io::stdin().lock().lines() {
        let p = line.unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        let parts: Vec<String> =
            Dialect::ALL.iter().map(|d| format!("\"{}\":{}", d.id(), obj(&loader.load(*d, &text)))).collect();
        writeln!(w, "{{\"file\":{},{}}}", esc(&p), parts.join(",")).unwrap();
    }
}
