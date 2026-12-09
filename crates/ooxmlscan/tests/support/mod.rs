//! Shared helpers: read an unpacked package from a directory, the fixture manifest.
#![allow(dead_code)]

use ooxmlscan::Package;
use std::path::{Path, PathBuf};

/// The unpacked fixture set; `OOXMLSCAN_FIXTURES` points at a freshly generated one
/// (verify-full does that to catch drift in the generators).
pub fn fixtures_dir() -> PathBuf {
    match std::env::var_os("OOXMLSCAN_FIXTURES") {
        Some(p) => PathBuf::from(p),
        None => Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures"),
    }
}

/// Every file under `dir`, as parts named by their relative path.
pub fn load_dir(dir: &Path) -> Package {
    let mut pkg = Package::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else {
                let rel = p.strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/");
                pkg.insert(&rel, std::fs::read(&p).unwrap());
            }
        }
    }
    pkg
}

/// (fixture, place id, marker) lines; marker "-" means "a finding, no text".
pub fn manifest() -> Vec<(String, String, String)> {
    let text = std::fs::read_to_string(fixtures_dir().join("manifest.tsv")).unwrap();
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let mut it = l.split('\t');
            (it.next().unwrap().into(), it.next().unwrap().into(), it.next().unwrap().into())
        })
        .collect()
}

/// Fixture names in manifest order.
pub fn fixture_names() -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for (n, _, _) in manifest() {
        if !v.contains(&n) {
            v.push(n);
        }
    }
    v
}

/// Tiny deterministic PRNG (xorshift64*).
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.max(1))
    }
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() % n as u64) as usize }
    }
    pub fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len())]
    }
}
