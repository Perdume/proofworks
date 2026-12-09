//! Stored arrays: the smallest sequence covering arrays this crate knows.
//!
//! Each file in `catalog/` holds one array, one row per line, events
//! `0..v-1`. `make verify` re-checks every file with the Rust and the
//! independent Python verifier and compares its size with `bounds.tsv`.

/// One stored array.
#[derive(Clone, Copy, Debug)]
pub struct CatalogEntry {
    /// Strength.
    pub t: usize,
    /// Number of events.
    pub v: usize,
    /// Number of rows.
    pub n: usize,
    /// True when n is the proved minimum SeqCAN(t, v).
    pub exact: bool,
    /// The rows, one per line.
    pub text: &'static str,
}

macro_rules! entry {
    ($t:expr, $v:expr, $n:expr, $exact:expr, $file:expr) => {
        CatalogEntry { t: $t, v: $v, n: $n, exact: $exact, text: include_str!(concat!("../catalog/", $file)) }
    };
}

include!("catalog_list.rs");

/// The stored array for (t, v), if any: rows of event indices.
pub fn best(t: usize, v: usize) -> Option<alloc::vec::Vec<alloc::vec::Vec<u16>>> {
    let e = CATALOG.iter().find(|e| e.t == t && e.v == v)?;
    let mut rows = alloc::vec::Vec::new();
    for line in e.text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        rows.push(line.split_whitespace().filter_map(|x| x.parse().ok()).collect());
    }
    Some(rows)
}

/// (t, v, n, exact) of every stored array.
pub fn catalog_sizes() -> impl Iterator<Item = (usize, usize, usize, bool)> {
    CATALOG.iter().map(|e| (e.t, e.v, e.n, e.exact))
}
