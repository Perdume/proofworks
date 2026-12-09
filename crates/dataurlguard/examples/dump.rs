//! Research helper for research/dataurlguard/oracles.py.
//!
//!   dump canon CORPUS    JSON array of the canonical forms (base64, and
//!                        percent when the body is UTF-8) of every input
//!                        browsers load, deduplicated, in corpus order
//!   dump models CORPUS   {"dataurlguard": [...], "<backend>": [...]} rows in
//!                        the oracle record format, for fresh-corpus checks
#[path = "../tests/common/json.rs"]
mod json;

use dataurlguard::models::Backend;
use dataurlguard::{Encoding, canonicalize};

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args[1] == "base64" {
        return base64_table(&args[2], args[3].parse().unwrap());
    }
    let corpus = json::Json::parse(&std::fs::read_to_string(&args[2]).unwrap());
    let inputs: Vec<&str> = corpus.arr().iter().map(|c| c.str().unwrap()).collect();
    match args[1].as_str() {
        "canon" => {
            let mut seen = std::collections::HashSet::new();
            let mut out = Vec::new();
            for i in &inputs {
                let Ok(d) = dataurlguard::parse(i) else { continue };
                for e in [Encoding::Base64, Encoding::Percent] {
                    if let Some(c) = canonicalize(&d, e) {
                        if seen.insert(c.clone()) {
                            out.push(json::quote_ascii(&c));
                        }
                    }
                }
            }
            println!("[\n{}\n]", out.join(",\n"));
        }
        "models" => {
            let mut cols = vec![(
                "dataurlguard".to_string(),
                inputs
                    .iter()
                    .map(|i| match dataurlguard::parse(i) {
                        Ok(d) => format!("[1, {}, \"{}\"]", json::quote_ascii(&d.mime_type.to_string()), hex(&d.body)),
                        Err(_) => "[0]".into(),
                    })
                    .collect::<Vec<_>>(),
            )];
            for b in Backend::ALL {
                cols.push((
                    b.name().to_string(),
                    inputs
                        .iter()
                        .map(|i| match b.decode(i) {
                            Ok(d) => {
                                let t = d.type_.as_deref().map(json::quote_ascii).unwrap_or("null".into());
                                match &d.raw_type {
                                    Some(r) => format!("[1, {t}, \"{}\", {}]", hex(&d.body), json::quote_ascii(r)),
                                    None => format!("[1, {t}, \"{}\"]", hex(&d.body)),
                                }
                            }
                            Err(_) => "[0]".into(),
                        })
                        .collect(),
                ));
            }
            let parts: Vec<String> = cols.iter().map(|(n, rows)| format!("{}: [\n{}\n]", json::quote_ascii(n), rows.join(",\n"))).collect();
            println!("{{{}}}", parts.join(",\n"));
        }
        other => panic!("unknown command {other}"),
    }
}

/// `dump base64 ALPHABET_HEX MAXLEN`: forgiving-base64 of every string over
/// the alphabet up to MAXLEN, as hex or "!" (same order as atob.mjs).
fn base64_table(alphabet_hex: &str, max_len: usize) {
    let alphabet: Vec<u8> = (0..alphabet_hex.len()).step_by(2).map(|i| u8::from_str_radix(&alphabet_hex[i..i + 2], 16).unwrap()).collect();
    let mut idx: Vec<usize> = Vec::new();
    let mut out = String::new();
    loop {
        let s: Vec<u8> = idx.iter().map(|&i| alphabet[i]).collect();
        match dataurlguard::base64::forgiving_decode(&s) {
            Some(b) => out.push_str(&hex(&b)),
            None => out.push('!'),
        }
        out.push('\n');
        let mut k = idx.len();
        loop {
            if k == 0 {
                if idx.len() == max_len {
                    print!("{out}");
                    return;
                }
                idx = vec![0; idx.len() + 1];
                break;
            }
            k -= 1;
            idx[k] += 1;
            if idx[k] < alphabet.len() {
                break;
            }
            idx[k] = 0;
        }
    }
}
