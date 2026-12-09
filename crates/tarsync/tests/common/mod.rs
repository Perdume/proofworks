//! Shared by the integration tests and the research examples.
#![allow(dead_code)]
pub mod archgen;
pub mod bounded;
pub mod sha256;

use tarsync::{Ambiguity, Canonical, Event, Kind, Member, Policy, Verifier, BLOCK};

/// Oracle-format member list (see research/tarsync/oracles/README.md),
/// serialized the way `research/tarsync/record.py` digests it. mtime is
/// left out: it is not part of the agreement claim (tar-rs ignores pax mtime).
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
            "{}\x1f{}\x1f{}\x1f{}\x1f{}\x1f{}\x1f{}\x1f{}\x1f{}\x1e",
            m.kind.letter(),
            sha256::hex(name.as_bytes()),
            sha256::hex(m.link.as_bytes()),
            size,
            m.mode,
            sha,
            m.uid,
            m.gid,
            dev
        ));
    }
    s
}

/// Member mtimes, compared with a one-second tolerance (sub-second rounding).
pub fn mtimes(c: &Canonical) -> String {
    let v: Vec<String> = c.members.iter().map(|m| m.mtime.to_string()).collect();
    if v.is_empty() { "-".into() } else { v.join(",") }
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

/// Replay a header-only skeleton (see examples/corpus.rs): feed its blocks
/// to a verifier, skipping member data without consuming skeleton blocks.
pub fn replay(skel: &[u8], policy: Policy) -> (Result<(), Ambiguity>, Vec<Member>) {
    let mut v = Verifier::new(policy);
    let mut members = Vec::new();
    let mut blocks = skel.chunks_exact(BLOCK);
    loop {
        if v.data_left().is_some() {
            v.skip_data();
            continue;
        }
        let Some(b) = blocks.next() else { break };
        match v.feed(b.try_into().unwrap()) {
            Ok(Event::Member(m)) => members.push(m),
            Ok(_) => {}
            Err(e) => return (Err(e), members),
        }
    }
    (v.finish(0, true), members)
}

/// Frames of a skeleton pack: `TSK1`, then per archive u16 name length,
/// name, u32 block count, blocks.
pub fn unpack_skeletons(pack: &[u8]) -> Vec<(String, Vec<u8>)> {
    assert_eq!(&pack[..4], b"TSK1", "skeleton pack magic");
    let mut out = Vec::new();
    let mut p = 4;
    while p < pack.len() {
        let n = u16::from_le_bytes([pack[p], pack[p + 1]]) as usize;
        let name = String::from_utf8(pack[p + 2..p + 2 + n].to_vec()).unwrap();
        p += 2 + n;
        let k = u32::from_le_bytes(pack[p..p + 4].try_into().unwrap()) as usize;
        p += 4;
        out.push((name, pack[p..p + k * BLOCK].to_vec()));
        p += k * BLOCK;
    }
    out
}
