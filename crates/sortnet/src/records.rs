//! Snapshot of the best known bounds, used to tag record networks.
//!
//! Source: B. Dobbelaere, "Smallest and fastest sorting networks for a given number of inputs",
//! <https://bertdobbelaere.github.io/sorting_networks.html>, table as of its 2026-11-20 update
//! (checked 2026-12-08). Depth upper bounds for 27 and 28 are from C. Wang, arXiv:2511.04107.

/// Best known depth upper bound for `n` channels (index = n), `n <= 32`.
pub const DEPTH_UB: [usize; 33] = [
    0, 0, 1, 3, 3, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 9, 9, // 0..=16
    10, 11, 11, 11, 12, 12, 12, 12, 13, 13, 13, 13, // 17..=28
    14, 14, 14, 14, // 29..=32
];

/// Best known size (comparator count) upper bound for `n` channels, `n <= 32`.
pub const SIZE_UB: [usize; 33] = [
    0, 0, 1, 3, 5, 9, 12, 16, 19, 25, 29, 35, 39, 45, 51, 56, 60, // 0..=16
    71, 77, 85, 91, 99, 106, 114, 120, 130, 138, 147, 155, // 17..=28
    164, 172, 180, 185, // 29..=32
];

/// Depth lower bound proven for `n` channels (10 for every n >= 17 after the table's
/// 2026-11-20 correction).
pub fn depth_lb(n: usize) -> usize {
    const LB: [usize; 17] = [0, 0, 1, 3, 3, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 9, 9];
    if n <= 16 { LB[n] } else { 10 }
}

/// Record classification of a verified sorting network.
pub fn classify(n: usize, depth: usize, size: usize) -> &'static str {
    if n > 32 {
        return "n>32 (not in snapshot)";
    }
    if depth < DEPTH_UB[n] {
        "RECORD: depth below best known upper bound"
    } else if size < SIZE_UB[n] {
        "RECORD: size below best known upper bound"
    } else if depth == DEPTH_UB[n] {
        "matches best known depth"
    } else {
        "not a record"
    }
}
