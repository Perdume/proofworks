//! Built-in networks.
//!
//! Generated families (Batcher odd-even merge sort for every `n`) plus the networks stored in
//! `crates/sortnet/networks/*.txt`, each of which `make verify` re-checks exhaustively. The
//! lookup functions return the best stored network by size or by depth, falling back to Batcher.

use crate::network::{Network, batcher_odd_even};

/// Stored networks: (file name, text). File names are `n<N>_d<D>_s<S>[_tag].txt`.
pub const STORED: &[(&str, &str)] = &[
    (
        "n28_d13_s167_repro.txt",
        include_str!("../networks/n28_d13_s167_repro.txt"),
    ),
    (
        "n29_d14_s179_drop.txt",
        include_str!("../networks/n29_d14_s179_drop.txt"),
    ),
    (
        "n30_d14_s187_drop.txt",
        include_str!("../networks/n30_d14_s187_drop.txt"),
    ),
    (
        "n31_d14_s192_drop.txt",
        include_str!("../networks/n31_d14_s192_drop.txt"),
    ),
    (
        "n32_d14_s197_repro.txt",
        include_str!("../networks/n32_d14_s197_repro.txt"),
    ),
];

/// All stored networks, parsed.
pub fn stored() -> Vec<(&'static str, Network)> {
    STORED
        .iter()
        .map(|(name, text)| {
            (
                *name,
                Network::parse(text, None).expect("stored network parses"),
            )
        })
        .collect()
}

fn candidates(n: usize) -> Vec<Network> {
    let mut v = vec![batcher_odd_even(n)];
    for (_, net) in stored() {
        if net.channels() == n {
            v.push(net);
        }
    }
    v
}

/// The stored or generated sorting network for `n` channels with the fewest comparators
/// (ties: fewer layers).
pub fn best_size(n: usize) -> Network {
    candidates(n)
        .into_iter()
        .min_by_key(|x| (x.size(), x.depth()))
        .unwrap()
}

/// The stored or generated sorting network for `n` channels with the fewest layers
/// (ties: fewer comparators).
pub fn best_depth(n: usize) -> Network {
    candidates(n)
        .into_iter()
        .min_by_key(|x| (x.depth(), x.size()))
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_networks_sort_and_match_their_names() {
        for (name, net) in stored() {
            let expect = format!("n{}_d{}_s{}_", net.channels(), net.depth(), net.size());
            assert!(name.starts_with(&expect), "{name}: header says {expect}");
            assert!(crate::verify(&net).sorts, "{name} does not sort");
        }
    }

    #[test]
    fn lookups_never_lose_to_batcher() {
        for n in 2..=32 {
            let b = batcher_odd_even(n);
            assert!(best_size(n).size() <= b.size());
            assert!(best_depth(n).depth() <= b.depth());
        }
        assert_eq!(best_depth(32).depth(), 14);
    }
}
