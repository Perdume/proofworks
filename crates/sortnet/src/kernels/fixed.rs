//! Straight-line forms of the built-in 8-, 16- and 32-key networks.
//!
//! The batch kernel normally walks a comparator list at run time, so the transposed keys live
//! in memory and every comparator costs two loads and two stores per vector. For the three
//! sizes that matter most, the same comparators are written out here as straight-line code over
//! a local `[[T; L]; N]` block (`L` lanes = arrays per SIMD register), which lets LLVM keep the
//! block in registers and spill only what does not fit. The lists are generated, and a test
//! keeps them equal to the run-time table.

use super::Key;

/// One SIMD register's worth of keys (or a plain array of keys) that a comparator can act on.
pub(crate) trait Lanes: Copy {
    /// Lane-wise `(min, max)`.
    fn minmax(a: Self, b: Self) -> (Self, Self);
}

/// The portable form: `L` keys, one per array.
impl<T: Key, const L: usize> Lanes for [T; L] {
    #[inline(always)]
    fn minmax(a: Self, b: Self) -> (Self, Self) {
        let mut lo = a;
        let mut hi = b;
        for l in 0..L {
            lo[l] = T::kmin(a[l], b[l]);
            hi[l] = T::kmax(a[l], b[l]);
        }
        (lo, hi)
    }
}

macro_rules! fixed_net {
    ($name:ident, $list:ident, $n:literal, [$(($i:literal, $j:literal)),* $(,)?]) => {
        /// Comparator list of the straight-line network.
        pub(crate) const $list: &[(u8, u8)] = &[$(($i, $j)),*];
        #[inline(always)]
        pub(crate) fn $name<V: Lanes>(w: &mut [V; $n]) {
            let mut v = *w;
            $({
                let (a, b) = V::minmax(v[$i], v[$j]);
                v[$i] = a;
                v[$j] = b;
            })*
            *w = v;
        }
    };
}

// Generated from `sortnet gen batcher N` (the built-in networks for 8, 16 and 32 keys);
// the test `fixed_networks_match_table` keeps these lists equal to `best_size(N)`.
fixed_net!(
    net8,
    NET8,
    8,
    [
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
        (0, 2),
        (1, 3),
        (4, 6),
        (5, 7),
        (2, 4),
        (3, 5),
        (0, 1),
        (6, 7),
        (2, 3),
        (4, 5),
        (1, 4),
        (3, 6),
        (1, 2),
        (3, 4),
        (5, 6)
    ]
);
fixed_net!(
    net16,
    NET16,
    16,
    [
        (0, 8),
        (1, 9),
        (2, 10),
        (3, 11),
        (4, 12),
        (5, 13),
        (6, 14),
        (7, 15),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
        (8, 12),
        (9, 13),
        (10, 14),
        (11, 15),
        (4, 8),
        (5, 9),
        (6, 10),
        (7, 11),
        (0, 2),
        (1, 3),
        (12, 14),
        (13, 15),
        (4, 6),
        (5, 7),
        (8, 10),
        (9, 11),
        (0, 1),
        (14, 15),
        (2, 8),
        (3, 9),
        (6, 12),
        (7, 13),
        (2, 4),
        (3, 5),
        (6, 8),
        (7, 9),
        (10, 12),
        (11, 13),
        (2, 3),
        (4, 5),
        (6, 7),
        (8, 9),
        (10, 11),
        (12, 13),
        (1, 8),
        (3, 10),
        (5, 12),
        (7, 14),
        (1, 4),
        (3, 6),
        (5, 8),
        (7, 10),
        (9, 12),
        (11, 14),
        (1, 2),
        (3, 4),
        (5, 6),
        (7, 8),
        (9, 10),
        (11, 12),
        (13, 14)
    ]
);
fixed_net!(
    net32,
    NET32,
    32,
    [
        (0, 16),
        (1, 17),
        (2, 18),
        (3, 19),
        (4, 20),
        (5, 21),
        (6, 22),
        (7, 23),
        (8, 24),
        (9, 25),
        (10, 26),
        (11, 27),
        (12, 28),
        (13, 29),
        (14, 30),
        (15, 31),
        (0, 8),
        (1, 9),
        (2, 10),
        (3, 11),
        (4, 12),
        (5, 13),
        (6, 14),
        (7, 15),
        (16, 24),
        (17, 25),
        (18, 26),
        (19, 27),
        (20, 28),
        (21, 29),
        (22, 30),
        (23, 31),
        (8, 16),
        (9, 17),
        (10, 18),
        (11, 19),
        (12, 20),
        (13, 21),
        (14, 22),
        (15, 23),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
        (24, 28),
        (25, 29),
        (26, 30),
        (27, 31),
        (8, 12),
        (9, 13),
        (10, 14),
        (11, 15),
        (16, 20),
        (17, 21),
        (18, 22),
        (19, 23),
        (0, 2),
        (1, 3),
        (28, 30),
        (29, 31),
        (4, 16),
        (5, 17),
        (6, 18),
        (7, 19),
        (12, 24),
        (13, 25),
        (14, 26),
        (15, 27),
        (0, 1),
        (30, 31),
        (4, 8),
        (5, 9),
        (6, 10),
        (7, 11),
        (12, 16),
        (13, 17),
        (14, 18),
        (15, 19),
        (20, 24),
        (21, 25),
        (22, 26),
        (23, 27),
        (4, 6),
        (5, 7),
        (8, 10),
        (9, 11),
        (12, 14),
        (13, 15),
        (16, 18),
        (17, 19),
        (20, 22),
        (21, 23),
        (24, 26),
        (25, 27),
        (2, 16),
        (3, 17),
        (6, 20),
        (7, 21),
        (10, 24),
        (11, 25),
        (14, 28),
        (15, 29),
        (2, 8),
        (3, 9),
        (6, 12),
        (7, 13),
        (10, 16),
        (11, 17),
        (14, 20),
        (15, 21),
        (18, 24),
        (19, 25),
        (22, 28),
        (23, 29),
        (2, 4),
        (3, 5),
        (6, 8),
        (7, 9),
        (10, 12),
        (11, 13),
        (14, 16),
        (15, 17),
        (18, 20),
        (19, 21),
        (22, 24),
        (23, 25),
        (26, 28),
        (27, 29),
        (2, 3),
        (4, 5),
        (6, 7),
        (8, 9),
        (10, 11),
        (12, 13),
        (14, 15),
        (16, 17),
        (18, 19),
        (20, 21),
        (22, 23),
        (24, 25),
        (26, 27),
        (28, 29),
        (1, 16),
        (3, 18),
        (5, 20),
        (7, 22),
        (9, 24),
        (11, 26),
        (13, 28),
        (15, 30),
        (1, 8),
        (3, 10),
        (5, 12),
        (7, 14),
        (9, 16),
        (11, 18),
        (13, 20),
        (15, 22),
        (17, 24),
        (19, 26),
        (21, 28),
        (23, 30),
        (1, 4),
        (3, 6),
        (5, 8),
        (7, 10),
        (9, 12),
        (11, 14),
        (13, 16),
        (15, 18),
        (17, 20),
        (19, 22),
        (21, 24),
        (23, 26),
        (25, 28),
        (27, 30),
        (1, 2),
        (3, 4),
        (5, 6),
        (7, 8),
        (9, 10),
        (11, 12),
        (13, 14),
        (15, 16),
        (17, 18),
        (19, 20),
        (21, 22),
        (23, 24),
        (25, 26),
        (27, 28),
        (29, 30)
    ]
);

/// Whether `net` (for `n` channels) is one of the straight-line networks.
pub(crate) fn is_fixed(net: &[(u8, u8)], n: usize) -> bool {
    match n {
        8 => net == NET8,
        16 => net == NET16,
        32 => net == NET32,
        _ => false,
    }
}

/// Apply the straight-line network for `N` channels to a block of registers. Only call it after
/// [`is_fixed`] returned true for `N`.
#[inline(always)]
pub(crate) fn apply<V: Lanes, const N: usize>(w: &mut [V; N]) {
    let s: &mut [V] = w;
    match N {
        8 => net8::<V>(s.try_into().unwrap()),
        16 => net16::<V>(s.try_into().unwrap()),
        32 => net32::<V>(s.try_into().unwrap()),
        _ => unreachable!("no straight-line network for {N} keys"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_networks_match_table() {
        for (n, list) in [(8, NET8), (16, NET16), (32, NET32)] {
            let table: Vec<(u8, u8)> = crate::networks::best_size(n).comparators().collect();
            assert_eq!(list, &table[..], "regenerate the {n}-key list");
            assert!(is_fixed(&table, n));
        }
    }

    #[test]
    fn straight_line_code_sorts_every_binary_input() {
        // all 2^8 and 2^16 inputs, 4 lanes at a time; 32 keys: 10^4 random inputs
        fn check<const N: usize>(inputs: impl Iterator<Item = [u32; N]>) {
            let mut block = [[0u32; 4]; N];
            let mut batch = Vec::new();
            for x in inputs {
                batch.push(x);
                if batch.len() == 4 {
                    for (l, a) in batch.iter().enumerate() {
                        for c in 0..N {
                            block[c][l] = a[c];
                        }
                    }
                    apply(&mut block);
                    for (l, a) in batch.iter().enumerate() {
                        let mut want = *a;
                        want.sort_unstable();
                        let got: [u32; N] = std::array::from_fn(|c| block[c][l]);
                        assert_eq!(got, want);
                    }
                    batch.clear();
                }
            }
        }
        check::<8>((0u32..1 << 8).map(|m| std::array::from_fn(|c| (m >> c) & 1)));
        check::<16>((0u32..1 << 16).map(|m| std::array::from_fn(|c| (m >> c) & 1)));
        let mut s = 1u64;
        check::<32>((0..10_000).map(|_| {
            std::array::from_fn(|_| {
                s = s
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                (s >> 40) as u32
            })
        }));
    }
}
