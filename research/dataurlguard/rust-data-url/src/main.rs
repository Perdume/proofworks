//! Prints, for every corpus input (one JSON string per line between `[` and
//! `]`), `[1, mime, body_hex]` or `[0, error]` as data-url 0.3.2 decodes it.
use std::io::Read;

fn main() {
    let mut s = String::new();
    std::fs::File::open(std::env::args().nth(1).unwrap()).unwrap().read_to_string(&mut s).unwrap();
    let mut rows = Vec::new();
    for line in s.lines() {
        let l = line.trim_end_matches(',');
        if !l.starts_with('"') {
            continue;
        }
        let input = unjson(l);
        let row = match data_url::DataUrl::process(&input) {
            Err(e) => format!("[0, \"{e:?}\"]"),
            Ok(d) => match d.decode_to_vec() {
                Err(_) => "[0, \"InvalidBase64\"]".to_string(),
                Ok((body, _frag)) => {
                    let hex: String = body.iter().map(|b| format!("{b:02x}")).collect();
                    format!("[1, {}, \"{hex}\"]", json(&d.mime_type().to_string()))
                }
            },
        };
        rows.push(row);
    }
    println!("[\n{}\n]", rows.join(",\n"));
}

fn json(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 || (c as u32) > 0x7e => {
                let mut b = [0u16; 2];
                for u in c.encode_utf16(&mut b) {
                    o.push_str(&format!("\\u{u:04x}"));
                }
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// Decode one ASCII JSON string literal (the corpus is written with ensure_ascii).
fn unjson(l: &str) -> String {
    let b: Vec<char> = l[1..l.len() - 1].chars().collect();
    let mut units: Vec<u16> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == '\\' {
            let e = b[i + 1];
            i += 2;
            match e {
                'n' => units.push(10),
                't' => units.push(9),
                'r' => units.push(13),
                'b' => units.push(8),
                'f' => units.push(12),
                'u' => {
                    let h: String = b[i..i + 4].iter().collect();
                    units.push(u16::from_str_radix(&h, 16).unwrap());
                    i += 4;
                }
                c => units.push(c as u16),
            }
        } else {
            units.push(b[i] as u16);
            i += 1;
        }
    }
    String::from_utf16_lossy(&units)
}
