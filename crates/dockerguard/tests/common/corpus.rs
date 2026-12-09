//! The checked-in corpus (crates/dockerguard/corpus) and shared helpers for
//! the differential tests and `examples/difftool.rs`.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

pub fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

pub fn read_frames_bytes(data: &[u8]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 4 <= data.len() {
        let n = u32::from_le_bytes(data[i..i + 4].try_into().unwrap()) as usize;
        out.push(data[i + 4..i + 4 + n].to_vec());
        i += 4 + n;
    }
    out
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut es: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    es.sort();
    for p in es {
        if p.is_dir() {
            walk(&p, out);
        } else {
            out.push(p);
        }
    }
}

/// Every corpus document as (name, bytes), in a fixed order: `*.Dockerfile`
/// files by path, then each document of each `*.frames` file as `path#i`.
pub fn load_corpus() -> Vec<(String, Vec<u8>)> {
    let root = crate_dir().join("corpus");
    let mut files = Vec::new();
    walk(&root, &mut files);
    let mut out = Vec::new();
    for p in &files {
        let rel = p
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if rel.ends_with(".Dockerfile") {
            out.push((rel, std::fs::read(p).unwrap()));
        }
    }
    for p in &files {
        let rel = p
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if rel.ends_with(".frames") {
            for (i, d) in read_frames_bytes(&std::fs::read(p).unwrap())
                .into_iter()
                .enumerate()
            {
                out.push((format!("{rel}#{i}"), d));
            }
        }
    }
    out
}

/// Seeds for the `mutate` generator: the corpus documents.
pub fn seeds() -> Vec<Vec<u8>> {
    load_corpus().into_iter().map(|(_, d)| d).collect()
}

/// The generated sets recorded in tests/data/gen-<kind>.fnv.
pub const RECORDED: &[(&str, u64)] = &[
    ("heredoc", 10000),
    ("mixed", 10000),
    ("mutate", 10000),
    ("cont", 5000),
    ("long", 300),
    ("stages", 5000),
];

/// Low 32 bits of FNV-1a 64 of a canonical line, as 8 hex digits.
pub fn hash32(line: &[u8]) -> String {
    format!("{:08x}", dockerguard::dump::fnv1a(line) as u32)
}

/// dockerguard's prediction of the image config `User` in the JSON form the
/// image oracle prints; None when the file alone does not decide it.
pub fn predicted_user(d: &[u8]) -> Option<String> {
    let df = dockerguard::parse(d).ok()?;
    let st = dockerguard::model::stages(&df);
    if st.iter().any(|s| s.base.contains(&b'$')) {
        return None;
    }
    match dockerguard::model::final_user(&df)? {
        dockerguard::model::User::Unset => Some("\"\"".into()),
        u @ dockerguard::model::User::Set { .. } if u.is_dynamic() => None,
        dockerguard::model::User::Set { value, .. } => {
            let s = String::from_utf8(value).ok()?;
            let mut j = String::from("\"");
            for c in s.chars() {
                match c {
                    '"' => j.push_str("\\\""),
                    '\\' => j.push_str("\\\\"),
                    '\n' => j.push_str("\\n"),
                    '\r' => j.push_str("\\r"),
                    '\t' => j.push_str("\\t"),
                    '\u{8}' => j.push_str("\\b"),
                    '\u{c}' => j.push_str("\\f"),
                    c if (c as u32) < 0x20
                        || c == '<'
                        || c == '>'
                        || c == '&'
                        || c == '\u{2028}'
                        || c == '\u{2029}' =>
                    {
                        j.push_str(&format!("\\u{:04x}", c as u32))
                    }
                    c => j.push(c),
                }
            }
            j.push('"');
            Some(j)
        }
    }
}

/// The `user=` field of an image-oracle line, or None for an error line.
pub fn oracle_user(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("OK user=")?;
    rest.split(" entrypoint=").next()
}
