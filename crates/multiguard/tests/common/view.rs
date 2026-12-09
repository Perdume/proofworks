//! The comparable view of a verified form, as research/multiguard/oracles/run.py
//! normalizes each parser's output (`norm`, `digest`).
#![allow(dead_code)]

use multiguard::{Form, Part, Target};

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|c| format!("{c:02x}")).collect()
}

fn entry(p: &Part, body: &[u8]) -> String {
    let n = hex(p.name.as_bytes());
    let (f, t) = match &p.filename {
        None => ("-".to_string(), "-".to_string()),
        Some(f) => {
            let t = match p.essence() {
                None => "-".to_string(),
                Some(e) if e.is_empty() || e == "text/plain" => "-".to_string(),
                Some(e) => hex(e.as_bytes()),
            };
            (hex(f.as_bytes()), t)
        }
    };
    format!("n={n};f={f};t={t};d={}", hex(&body[p.data.clone()]))
}

/// `L:` the parts in order.
pub fn l_view(form: &Form, body: &[u8]) -> String {
    let e: Vec<String> = form.parts.iter().map(|p| entry(p, body)).collect();
    format!("L:{}", e.join("|"))
}

/// `M:` fields then files, each stably sorted by name bytes.
pub fn m_view(form: &Form, body: &[u8]) -> String {
    let mut fields: Vec<&Part> = form.parts.iter().filter(|p| !p.is_file()).collect();
    let mut files: Vec<&Part> = form.parts.iter().filter(|p| p.is_file()).collect();
    fields.sort_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()));
    files.sort_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()));
    let e: Vec<String> = fields
        .iter()
        .chain(files.iter())
        .map(|p| entry(p, body))
        .collect();
    format!("M:{}", e.join("|"))
}

pub fn view_for(t: Target, form: &Form, body: &[u8]) -> String {
    if t.ordered() {
        l_view(form, body)
    } else {
        m_view(form, body)
    }
}

/// FNV-1a 64, as run.py's digest().
pub fn digest(s: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for &c in s.as_bytes() {
        h ^= c as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}
