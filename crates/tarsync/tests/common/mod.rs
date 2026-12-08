//! Shared by the integration tests and the research examples.
#![allow(dead_code)]
pub mod archgen;
pub mod sha256;

use tarsync::{Canonical, Kind};

/// Oracle-format member list (see research/tarsync/oracles/README.md),
/// serialized the way `research/tarsync/record.py` digests it.
pub fn listing_text(archive: &[u8], c: &Canonical) -> String {
    let mut s = String::new();
    for m in &c.members {
        let name = m.path.trim_end_matches('/');
        let (size, sha) = if m.kind == Kind::File {
            let d = c.data(archive, m);
            (d.len() as u64, sha256::hex(&sha256::sha256(d))[..16].to_string())
        } else {
            (0, String::new())
        };
        let dev = match m.kind {
            Kind::CharDevice | Kind::BlockDevice => format!("{},{}", m.devmajor, m.devminor),
            _ => String::new(),
        };
        s.push_str(&format!(
            "{}\x1f{}\x1f{}\x1f{}\x1f{}\x1f{}\x1f{}\x1f{}\x1f{}\x1f{}\x1e",
            m.kind.letter(),
            sha256::hex(name.as_bytes()),
            sha256::hex(m.link.as_bytes()),
            size,
            m.mode,
            sha,
            m.uid,
            m.gid,
            m.mtime,
            dev
        ));
    }
    s
}

pub fn digest(text: &str) -> String {
    sha256::hex(&sha256::sha256(text.as_bytes()))[..12].to_string()
}

pub fn archive_id(a: &[u8]) -> String {
    sha256::hex(&sha256::sha256(a))[..12].to_string()
}

/// Generate archive `index` of set `set` ("x" exhaustive, "r" random).
pub fn generate(set: &str, index: u64) -> Vec<u8> {
    match set {
        "x" => archgen::exhaustive(index),
        _ => archgen::random(index),
    }
}
