//! Exhaustive 0-1 principle verifier.
//!
//! By the 0-1 principle a comparator network on `n` channels sorts every input iff it sorts all
//! `2^n` binary inputs. This verifier checks them bitsliced: 256 inputs share one machine word
//! per channel (`[u64; 4]`, one AVX2 register), so a comparator costs one AND and one OR.
//!
//! **First-layer compression.** A comparator `(i, j)` in the first layer maps the four input
//! pairs `00, 01, 10, 11` onto only three outputs `00, 01, 11`. Instead of enumerating inputs we
//! enumerate the states *after* layer 1: three per first-layer comparator and two per idle
//! channel. With a perfect first layer on 32 channels that is `3^16` states instead of `2^32`
//! (1.0 % of the work) and the set of vectors reaching layer 2 is exactly the same, so the
//! verdict, the counterexample and the never-swapping comparator set are unchanged.

use crate::network::Network;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Bits per bitsliced word.
pub(crate) const LANES: usize = 256;
/// One bitsliced word: 256 independent 0-1 inputs.
pub(crate) type W = [u64; 4];
const INNER: usize = 8; // log2(LANES) channels vary inside a word

/// Result of [`verify`].
#[derive(Debug, Clone)]
pub struct Report {
    /// True when every binary input is sorted.
    pub sorts: bool,
    /// Number of channels.
    pub channels: usize,
    /// Distinct post-first-layer states enumerated (including in-word duplicates).
    pub states_checked: u64,
    /// `2^n`, the number of binary inputs covered by the check.
    pub inputs_covered: u128,
    /// A binary input (bit `c` = channel `c`) that the network does not sort.
    pub counterexample: Option<u64>,
    /// Flat indices of comparators that never exchange their inputs (redundant). Only filled
    /// when the network sorts and tracking was requested.
    pub never_swaps: Vec<usize>,
    /// Wall time.
    pub elapsed: Duration,
}

/// Verify with all available threads, without redundancy tracking.
pub fn verify(net: &Network) -> Report {
    verify_with(net, 0, false)
}

/// Verify with `threads` worker threads (`0` = all available). With `track_redundant`, also
/// report comparators that never swap.
pub fn verify_with(net: &Network, threads: usize, track_redundant: bool) -> Report {
    let t0 = Instant::now();
    let n = net.channels();
    assert!(
        n <= 64,
        "exhaustive verification supports at most 64 channels"
    );
    if n <= 1 {
        return Report {
            sorts: true,
            channels: n,
            states_checked: 1 << n,
            inputs_covered: 1 << n,
            counterexample: None,
            never_swaps: (0..net.size()).collect(),
            elapsed: t0.elapsed(),
        };
    }
    let plan = Plan::new(net);
    let total = plan.total_blocks;
    let threads = if threads == 0 {
        std::thread::available_parallelism()
            .map(|p| p.get())
            .unwrap_or(1)
    } else {
        threads
    };
    let threads = threads.min(total.div_ceil(64).max(1) as usize).max(1);
    let chunk: u64 = (total / (threads as u64 * 64)).clamp(1, 1 << 14);
    let next = AtomicU64::new(0);
    let failed = AtomicBool::new(false);
    let first_bad = Mutex::new(None::<(u64, u64)>); // (block, input)
    let swapped = Mutex::new(vec![[0u64; 4]; plan.body.len()]);

    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                let mut local_sw =
                    vec![[0u64; 4]; if track_redundant { plan.body.len() } else { 0 }];
                loop {
                    if failed.load(Ordering::Relaxed) {
                        break;
                    }
                    let start = next.fetch_add(chunk, Ordering::Relaxed);
                    if start >= total {
                        break;
                    }
                    let end = (start + chunk).min(total);
                    let bad = crate::arch::verify_blocks(
                        &plan,
                        start,
                        end,
                        &mut local_sw,
                        track_redundant,
                    );
                    if let Some((blk, input)) = bad {
                        failed.store(true, Ordering::Relaxed);
                        let mut fb = first_bad.lock().unwrap();
                        if fb.is_none_or(|(b, _)| blk < b) {
                            *fb = Some((blk, input));
                        }
                        break;
                    }
                }
                if track_redundant {
                    let mut g = swapped.lock().unwrap();
                    for (a, b) in g.iter_mut().zip(&local_sw) {
                        for k in 0..4 {
                            a[k] |= b[k];
                        }
                    }
                }
            });
        }
    });

    let bad = first_bad.into_inner().unwrap();
    let sorts = bad.is_none();
    let mut never_swaps = Vec::new();
    if sorts && track_redundant {
        let sw = swapped.into_inner().unwrap();
        for (k, w) in sw.iter().enumerate() {
            if w.iter().all(|&x| x == 0) {
                never_swaps.push(plan.body_flat[k]);
            }
        }
        never_swaps.sort_unstable();
    }
    Report {
        sorts,
        channels: n,
        states_checked: total * LANES as u64,
        inputs_covered: 1u128 << n,
        counterexample: bad.map(|(_, x)| x),
        never_swaps,
        elapsed: t0.elapsed(),
    }
}

/// Enumeration plan: which channels vary inside a word, which are enumerated per block.
pub(crate) struct Plan {
    pub n: usize,
    /// Inner channels and their lane patterns.
    pub inner: Vec<(u8, W)>,
    /// Outer first-layer pairs `(min_channel, max_channel)`, ternary digits.
    pub pairs: Vec<(u8, u8)>,
    /// Outer idle channels, binary digits.
    pub singles: Vec<u8>,
    /// Comparators applied per block (inner first-layer ones, then layers 2..).
    pub body: Vec<(u8, u8)>,
    /// Flat index (in the original network) of each body comparator.
    pub body_flat: Vec<usize>,
    pub total_blocks: u64,
}

impl Plan {
    fn new(net: &Network) -> Plan {
        let n = net.channels();
        let first: &[(u8, u8)] = net.layers().first().map(|l| l.as_slice()).unwrap_or(&[]);
        let mut used = vec![false; n];
        for &(i, j) in first {
            used[i as usize] = true;
            used[j as usize] = true;
        }
        let mut inner_ch: Vec<u8> = Vec::new();
        let mut inner_pairs = Vec::new(); // indices into `first`
        let mut pairs = Vec::new();
        for (k, &(i, j)) in first.iter().enumerate() {
            if inner_ch.len() + 2 <= INNER {
                inner_ch.push(i);
                inner_ch.push(j);
                inner_pairs.push(k);
            } else {
                pairs.push((i, j));
            }
        }
        let mut singles = Vec::new();
        for c in 0..n as u8 {
            if !used[c as usize] {
                if inner_ch.len() < INNER {
                    inner_ch.push(c);
                } else {
                    singles.push(c);
                }
            }
        }
        let inner = inner_ch
            .iter()
            .enumerate()
            .map(|(k, &c)| {
                let mut w = [0u64; 4];
                for lane in 0..LANES {
                    if (lane >> k) & 1 == 1 {
                        w[lane / 64] |= 1u64 << (lane % 64);
                    }
                }
                (c, w)
            })
            .collect();
        let mut body = Vec::new();
        let mut body_flat = Vec::new();
        for &k in &inner_pairs {
            body.push(first[k]);
            body_flat.push(k);
        }
        let mut flat = first.len();
        for layer in net.layers().iter().skip(1) {
            for &c in layer {
                body.push(c);
                body_flat.push(flat);
                flat += 1;
            }
        }
        let total_blocks = 3u64.pow(pairs.len() as u32) << singles.len();
        Plan {
            n,
            inner,
            pairs,
            singles,
            body,
            body_flat,
            total_blocks,
        }
    }

    /// Reconstruct a binary *input* for lane `lane` of block `blk`.
    fn input_of(&self, blk: u64, lane: usize) -> u64 {
        let mut x = 0u64;
        for (k, &(c, _)) in self.inner.iter().enumerate() {
            if (lane >> k) & 1 == 1 {
                x |= 1 << c;
            }
        }
        let mut b = blk;
        for &(i, j) in &self.pairs {
            // states 0: (0,0), 1: (0 on i, 1 on j), 2: (1,1); any preimage works.
            match b % 3 {
                1 => x |= 1 << j,
                2 => x |= (1 << i) | (1 << j),
                _ => {}
            }
            b /= 3;
        }
        for &c in &self.singles {
            if b & 1 == 1 {
                x |= 1 << c;
            }
            b >>= 1;
        }
        x
    }
}

/// Check blocks `[start, end)`. Returns the first failing `(block, input)`. Inlined into the
/// arch-specific wrappers so it is compiled once per instruction set.
#[inline(always)]
pub(crate) fn blocks(
    plan: &Plan,
    start: u64,
    end: u64,
    swapped: &mut [W],
    track: bool,
) -> Option<(u64, u64)> {
    let n = plan.n;
    let mut w = [[0u64; 4]; 64];
    // Odometer over the outer digits.
    let np = plan.pairs.len();
    let mut digits = vec![0u8; np + plan.singles.len()];
    let mut b = start;
    for d in digits.iter_mut().take(np) {
        *d = (b % 3) as u8;
        b /= 3;
    }
    for d in digits.iter_mut().skip(np) {
        *d = (b & 1) as u8;
        b >>= 1;
    }
    const Z: W = [0; 4];
    const O: W = [!0; 4];
    for blk in start..end {
        for &(c, pat) in &plan.inner {
            w[c as usize] = pat;
        }
        for (k, &(i, j)) in plan.pairs.iter().enumerate() {
            let (a, b) = match digits[k] {
                0 => (Z, Z),
                1 => (Z, O),
                _ => (O, O),
            };
            w[i as usize] = a;
            w[j as usize] = b;
        }
        for (k, &c) in plan.singles.iter().enumerate() {
            w[c as usize] = if digits[np + k] == 1 { O } else { Z };
        }
        if track {
            for (k, &(i, j)) in plan.body.iter().enumerate() {
                let (a, b) = (w[i as usize], w[j as usize]);
                let mut lo = [0u64; 4];
                let mut hi = [0u64; 4];
                for t in 0..4 {
                    lo[t] = a[t] & b[t];
                    hi[t] = a[t] | b[t];
                    swapped[k][t] |= a[t] & !b[t];
                }
                w[i as usize] = lo;
                w[j as usize] = hi;
            }
        } else {
            for &(i, j) in &plan.body {
                let (a, b) = (w[i as usize], w[j as usize]);
                let mut lo = [0u64; 4];
                let mut hi = [0u64; 4];
                for t in 0..4 {
                    lo[t] = a[t] & b[t];
                    hi[t] = a[t] | b[t];
                }
                w[i as usize] = lo;
                w[j as usize] = hi;
            }
        }
        let mut acc = [0u64; 4];
        for c in 0..n - 1 {
            for t in 0..4 {
                acc[t] |= w[c][t] & !w[c + 1][t];
            }
        }
        if acc.iter().any(|&x| x != 0) {
            let t = acc.iter().position(|&x| x != 0).unwrap();
            let lane = t * 64 + acc[t].trailing_zeros() as usize;
            return Some((blk, plan.input_of(blk, lane)));
        }
        // advance odometer
        for (k, d) in digits.iter_mut().enumerate() {
            let radix = if k < np { 3 } else { 2 };
            *d += 1;
            if *d < radix {
                break;
            }
            *d = 0;
        }
    }
    None
}

/// Check that a network sorts every vector of an explicit set of 0-1 inputs (bit `c` =
/// channel `c`). Returns the first vector it fails on.
pub fn sorts_all(net: &Network, inputs: &[u64]) -> Option<u64> {
    let n = net.channels();
    inputs.iter().copied().find(|&v| {
        let out = net.apply_bits(v);
        let w = out.count_ones();
        out != sorted_vector(n, w)
    })
}

/// The sorted 0-1 vector on `n` channels with `w` ones (ones on the highest channels).
pub fn sorted_vector(n: usize, w: u32) -> u64 {
    if w == 0 {
        0
    } else {
        let ones = if w >= 64 { !0u64 } else { (1u64 << w) - 1 };
        ones << (n as u32 - w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::{batcher_odd_even, bitonic};

    fn brute(net: &Network) -> bool {
        let n = net.channels();
        (0u64..1 << n).all(|x| {
            let o = net.apply_bits(x);
            o == sorted_vector(n, o.count_ones())
        })
    }

    #[test]
    fn small_networks_match_brute_force() {
        for n in 2..=14 {
            let net = batcher_odd_even(n);
            assert!(verify(&net).sorts, "batcher n={n}");
            assert!(brute(&net));
            // every single-comparator deletion: verdict must match brute force
            for k in 0..net.size() {
                let m = net.without(&[k]);
                let r = verify_with(&m, 2, false);
                assert_eq!(r.sorts, brute(&m), "n={n} drop {k}");
                if let Some(x) = r.counterexample {
                    let o = m.apply_bits(x);
                    assert_ne!(
                        o,
                        sorted_vector(n, o.count_ones()),
                        "counterexample must fail"
                    );
                }
            }
        }
    }

    #[test]
    fn bitonic_sorts_and_redundancy() {
        let net = bitonic(16);
        let r = verify_with(&net, 0, true);
        assert!(r.sorts);
        // add a redundant comparator at the end: (0,1) after sorting never swaps
        let mut layers = net.layers().to_vec();
        layers.push(vec![(0, 1)]);
        let net2 = Network::from_layers(16, layers).unwrap();
        let r2 = verify_with(&net2, 0, true);
        assert!(r2.sorts);
        assert!(r2.never_swaps.contains(&(net2.size() - 1)));
    }

    #[test]
    fn untangled_generalized_network_sorts() {
        // Inverse of untangling: reverse a first-layer comparator and swap its channels in all
        // later comparators. The result is a generalized sorting network.
        let net = batcher_odd_even(12);
        let mut layers = net.layers().to_vec();
        let (i, j) = layers[0][0];
        layers[0][0] = (j, i);
        for l in layers.iter_mut().skip(1) {
            for c in l.iter_mut() {
                for x in [&mut c.0, &mut c.1] {
                    if *x == i {
                        *x = j
                    } else if *x == j {
                        *x = i
                    }
                }
            }
        }
        let g = Network::from_layers(12, layers).unwrap();
        assert!(!g.is_standard());
        let u = g.untangle();
        assert!(u.is_standard());
        assert!(verify(&u).sorts);
    }
}
