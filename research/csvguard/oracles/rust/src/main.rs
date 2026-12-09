//! csvguard oracle: the `csv` crate with a default ReaderBuilder (has_headers(false) so the
//! first row is reported too; it still sets the expected row length).
//!
//!     csv-rs < STREAM
//!
//! One JSON line per document: {"rows": [...], "err": null | "kind"}; rows read before the
//! first error are kept. JSON is written by hand (no serde) and fields are UTF-8.
use std::io::{Read, Write};

fn json_str(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn main() {
    let mut data = Vec::new();
    std::io::stdin().read_to_end(&mut data).unwrap();
    let mut out = String::new();
    let mut i = 0;
    while i < data.len() {
        let nl = i + data[i..].iter().position(|&b| b == b'\n').unwrap();
        let n: usize = std::str::from_utf8(&data[i..nl]).unwrap().parse().unwrap();
        let doc = &data[nl + 1..nl + 1 + n];
        i = nl + 1 + n;
        let mut rdr = csv::ReaderBuilder::new().has_headers(false).from_reader(doc);
        let mut rows: Vec<Vec<String>> = Vec::new();
        let mut err: Option<String> = None;
        for rec in rdr.records() {
            match rec {
                Ok(r) => rows.push(r.iter().map(|s| s.to_string()).collect()),
                Err(e) => {
                    err = Some(match e.kind() {
                        csv::ErrorKind::UnequalLengths { .. } => "unequal-lengths".into(),
                        csv::ErrorKind::Utf8 { .. } => "utf8".into(),
                        k => format!("{k:?}"),
                    });
                    break;
                }
            }
        }
        out.push_str("{\"rows\":[");
        for (ri, r) in rows.iter().enumerate() {
            if ri > 0 {
                out.push(',');
            }
            out.push('[');
            for (fi, f) in r.iter().enumerate() {
                if fi > 0 {
                    out.push(',');
                }
                json_str(f, &mut out);
            }
            out.push(']');
        }
        out.push_str("],\"err\":");
        match &err {
            None => out.push_str("null"),
            Some(e) => json_str(e, &mut out),
        }
        out.push_str("}\n");
    }
    std::io::stdout().write_all(out.as_bytes()).unwrap();
}
