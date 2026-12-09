//! Search for low-depth sorting networks: prefix → greedy/beam layer → SAT suffix.
//!
//! The method follows Bundala & Závodný (2014), Codish et al. ("Sorting networks: to the end and
//! back again", JCSS 2019) and Wang ("Depth-13 sorting networks for 28 channels", 2025):
//!
//! 1. Fix a prefix `P` of the first layers (e.g. a hypercube/Green filter, or two stacked
//!    smaller prefixes). Only the set `outputs(P)` of 0-1 vectors it can produce matters: a
//!    suffix `S` makes `P;S` a sorting network iff `S` sorts every vector of `outputs(P)`.
//! 2. Extend `P` by one more layer with a beam search over reflection-symmetric comparator pairs,
//!    minimising `|outputs|` (Wang's greedy step).
//! 3. Encode "there is a reflection-symmetric suffix of depth `d` sorting `outputs(P)`" as CNF and
//!    hand it to a SAT solver. The encoding here is *windowed* and *one-directional*: per vector
//!    only the channels between its leading zeros and trailing ones get variables, and clauses
//!    only force 1s forward (each variable is an upper bound of the true value), which is
//!    enough because the output constraint pins the top `n - w` channels to 0 and comparators
//!    preserve the weight `w`.
//! 4. Decode a model, glue prefix and suffix, untangle, and re-check the whole network with the
//!    exhaustive verifier. Nothing is reported unless that check passes.

use crate::network::{Comparator, Network};
use std::collections::HashSet;
use std::fmt::Write as _;

/// A set of 0-1 vectors (bit `c` = channel `c`), sorted and deduplicated.
pub type VecSet = Vec<u64>;

/// Mirror-and-complement `rho(not v)`: if a reflection-symmetric network sorts `v`, it sorts this.
#[inline]
pub fn dual(v: u64, n: usize) -> u64 {
    let mask = if n == 64 { !0 } else { (1u64 << n) - 1 };
    (!v & mask).reverse_bits() >> (64 - n)
}

/// True when `v` is sorted (all ones on the highest channels).
#[inline]
pub fn is_sorted_vec(v: u64, n: usize) -> bool {
    v == crate::verify::sorted_vector(n, v.count_ones())
}

#[inline]
fn apply_cmp(v: u64, i: u8, j: u8) -> u64 {
    let m = ((v >> i) & !(v >> j)) & 1;
    v ^ ((m << i) | (m << j))
}

/// Apply one layer to every vector of a set.
pub fn apply_layer(set: &[u64], layer: &[Comparator]) -> VecSet {
    let mut out: Vec<u64> = set
        .iter()
        .map(|&v| layer.iter().fold(v, |v, &(i, j)| apply_cmp(v, i, j)))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// `outputs(net)`: every 0-1 vector the network can output. Computed by tracking independent
/// channel components and multiplying them out only when a comparator connects two of them, so
/// e.g. a 32-channel 5-layer hypercube prefix costs about 30k vector operations, not 2^32.
pub fn outputs(net: &Network) -> VecSet {
    outputs_fixed(net, &[])
}

/// [`outputs`] over the inputs whose channels in `fixed` hold the given bit (`true` = 1). With
/// 0-1 inputs, fixing channel `c` to 1 is the same as feeding it `+inf` and then removing it
/// ([`Network::remove_fixed_channels`]), so a suffix that sorts these vectors gives a network on
/// fewer channels: e.g. a 30-channel prefix with one channel fixed to 1 for a 29-channel search.
pub fn outputs_fixed(net: &Network, fixed: &[(usize, bool)]) -> VecSet {
    let n = net.channels();
    // comp[c] = component id; sets[id] = Some(vectors over that component's channels)
    let mut comp: Vec<usize> = (0..n).collect();
    let mut sets: Vec<Option<VecSet>> = (0..n)
        .map(|c| match fixed.iter().find(|&&(f, _)| f == c) {
            Some(&(_, true)) => Some(vec![1u64 << c]),
            Some(&(_, false)) => Some(vec![0]),
            None => Some(vec![0, 1u64 << c]),
        })
        .collect();
    for layer in net.layers() {
        for &(i, j) in layer {
            let (a, b) = (comp[i as usize], comp[j as usize]);
            if a != b {
                let sa = sets[a].take().unwrap();
                let sb = sets[b].take().unwrap();
                let mut prod = Vec::with_capacity(sa.len() * sb.len());
                for &x in &sa {
                    for &y in &sb {
                        prod.push(x | y);
                    }
                }
                sets[a] = Some(prod);
                for c in comp.iter_mut() {
                    if *c == b {
                        *c = a;
                    }
                }
            }
        }
        // apply the layer inside each touched component
        let mut touched: Vec<usize> = layer.iter().map(|&(i, _)| comp[i as usize]).collect();
        touched.sort_unstable();
        touched.dedup();
        for id in touched {
            let cmps: Vec<Comparator> = layer
                .iter()
                .copied()
                .filter(|&(i, _)| comp[i as usize] == id)
                .collect();
            let s = sets[id].take().unwrap();
            sets[id] = Some(apply_layer(&s, &cmps));
        }
    }
    let mut result = vec![0u64];
    for s in sets.into_iter().flatten() {
        let mut prod = Vec::with_capacity(result.len() * s.len());
        for &x in &result {
            for &y in &s {
                prod.push(x | y);
            }
        }
        result = prod;
    }
    result.sort_unstable();
    result.dedup();
    result
}

/// `d`-dimensional hypercube (Green filter) layers on `2^d` channels.
pub fn green(d: u32) -> Network {
    let n = 1usize << d;
    let layers = (0..d)
        .map(|k| {
            (0..n)
                .filter(|&i| i & (1 << k) == 0)
                .map(|i| (i as u8, (i | (1 << k)) as u8))
                .collect()
        })
        .collect();
    Network::from_layers(n, layers).unwrap()
}

/// Van Voorhis' 16-channel prefix: hypercube on 4 dimensions, then a fifth layer comparing
/// channels of equal Hamming weight symmetrically (Knuth TAOCP 5.3.4, Fig. 49).
pub fn van_voorhis16_prefix() -> Network {
    let mut net = green(4);
    let l5: Vec<Comparator> = vec![(1, 2), (4, 8), (3, 12), (5, 10), (6, 9), (7, 11), (13, 14)];
    let mut layers = net.layers().to_vec();
    layers.push(l5);
    net = Network::from_layers(16, layers).unwrap();
    net
}

/// Place `a` on channels `0..a.n` and `b` on the next `b.n` channels, layer by layer.
pub fn stack(a: &Network, b: &Network) -> Network {
    let na = a.channels();
    let d = a.depth().max(b.depth());
    let layers = (0..d)
        .map(|k| {
            let mut l: Vec<Comparator> = a.layers().get(k).cloned().unwrap_or_default();
            if let Some(lb) = b.layers().get(k) {
                l.extend(lb.iter().map(|&(i, j)| (i + na as u8, j + na as u8)));
            }
            l
        })
        .collect();
    Network::from_layers(na + b.channels(), layers).unwrap()
}

/// Place `outer` around `inner`: the top half of `outer`'s channels go first, then all of
/// `inner`, then the bottom half of `outer` (Wang's arrangement of a 16- and a 12-channel prefix
/// on 28 channels). If both parts are reflection-symmetric, so is the result. `outer` must have an
/// even number of channels.
pub fn nest(outer: &Network, inner: &Network) -> Network {
    let (no, ni) = (outer.channels(), inner.channels());
    assert!(no % 2 == 0, "outer prefix needs an even channel count");
    let h = no / 2;
    let map_o = |c: u8| if (c as usize) < h { c } else { c + ni as u8 };
    let d = outer.depth().max(inner.depth());
    let layers = (0..d)
        .map(|k| {
            let mut l: Vec<Comparator> = outer
                .layers()
                .get(k)
                .map(|l| l.iter().map(|&(i, j)| (map_o(i), map_o(j))).collect())
                .unwrap_or_default();
            if let Some(li) = inner.layers().get(k) {
                l.extend(li.iter().map(|&(i, j)| (i + h as u8, j + h as u8)));
            }
            l.sort_unstable();
            l
        })
        .collect();
    Network::from_layers(no + ni, layers).unwrap()
}

/// Every 0-1 vector on `n` channels (`n <= 24`).
pub fn all_vectors(n: usize) -> VecSet {
    assert!(n <= 24);
    (0..1u64 << n).collect()
}

/// Multi-level beam over whole prefixes: starting from the empty network on `n` channels, grow
/// `depth` layers; each layer is built by [`beam_layer`] (symmetric under `tau` if given) from
/// each of the `beam` best prefixes of the previous depth, and the `beam` prefixes with the
/// fewest outputs (distinct by [`signature`]) survive. Returns `(prefix, outputs)` best first.
pub fn grow_prefixes(
    n: usize,
    depth: usize,
    beam: usize,
    tau: Option<&[u8]>,
    threads: usize,
) -> Vec<(Network, VecSet)> {
    grow_from(Network::empty(n), depth, beam, tau, threads)
}

/// A reflection-symmetric first layer on `n` channels with `k` self-mirrored comparators
/// `(c, n-1-c)` (innermost channels) and the other top-half channels paired as `(0,1), (2,3), ...`
/// together with their mirror images. Up to symmetric relabeling, `k` is the only choice for a
/// maximal symmetric first layer.
pub fn symmetric_first_layer(n: usize, k: usize) -> Network {
    let h = n / 2;
    assert!(k <= h && (h - k) % 2 == 0, "need k <= n/2 and n/2 - k even");
    let mut l: Vec<Comparator> = Vec::new();
    for c in h - k..h {
        l.push((c as u8, (n - 1 - c) as u8));
    }
    let mut c = 0;
    while c + 1 < h - k {
        l.push((c as u8, (c + 1) as u8));
        l.push(((n - 2 - c) as u8, (n - 1 - c) as u8));
        c += 2;
    }
    l.sort_unstable();
    Network::from_layers(n, vec![l]).unwrap()
}

/// [`grow_prefixes`] starting from a given prefix (e.g. a fixed first layer).
pub fn grow_from(
    start: Network,
    depth: usize,
    beam: usize,
    tau: Option<&[u8]>,
    threads: usize,
) -> Vec<(Network, VecSet)> {
    let n = start.channels();
    let set0 = outputs(&start);
    let mut level: Vec<(Network, VecSet)> = vec![(start.clone(), set0)];
    for _ in start.depth()..depth {
        let mut next: Vec<(Network, VecSet)> = Vec::new();
        for (net, set) in &level {
            for p in beam_layer(n, set, beam, tau, threads) {
                if p.layer.is_empty() {
                    continue;
                }
                let mut layers = net.layers().to_vec();
                layers.push(p.layer.clone());
                next.push((Network::from_layers(n, layers).unwrap(), p.set));
            }
        }
        next.sort_by_key(|(net, set)| (set.len(), std::cmp::Reverse(net.size())));
        let mut seen = HashSet::new();
        next.retain(|(_, set)| seen.insert(signature(set, n)));
        next.truncate(beam);
        if next.is_empty() {
            break;
        }
        level = next;
    }
    level
}

/// Cheap isomorphism invariant of a vector set (used to keep the beam diverse): sorted column
/// sums, sorted row-weight histogram, and size. Isomorphic sets always collide; distinct sets
/// rarely do.
pub fn signature(set: &[u64], n: usize) -> Vec<u64> {
    let mut col = vec![0u64; n];
    let mut hist = vec![0u64; n + 1];
    for &v in set {
        hist[v.count_ones() as usize] += 1;
        for (c, s) in col.iter_mut().enumerate() {
            *s += (v >> c) & 1;
        }
    }
    // per mirror pair {c, n-1-c}: both column sums and how often both are 1 (this keeps
    // prefixes apart that are isomorphic only under non-symmetric relabelings)
    let mut both = vec![0u64; n / 2];
    for &v in set {
        for (c, b) in both.iter_mut().enumerate() {
            *b += (v >> c) & (v >> (n - 1 - c)) & 1;
        }
    }
    let mut colpairs: Vec<u64> = (0..n / 2)
        .map(|c| {
            let (a, b) = (col[c], col[n - 1 - c]);
            (a.min(b) << 42) | (a.max(b) << 21) | both[c]
        })
        .collect();
    colpairs.sort_unstable();
    let mut sig = vec![set.len() as u64];
    sig.extend(colpairs);
    sig.extend(hist);
    sig
}

/// One candidate prefix layer under construction.
#[derive(Clone)]
pub struct Partial {
    /// Comparators chosen so far for the new layer.
    pub layer: Vec<Comparator>,
    /// Outputs of prefix + partial layer.
    pub set: VecSet,
}

/// Wang's greedy step as a beam search: grow one new layer by adding a comparator together with
/// its mirror image under the involution `tau` (`(i, j)` -> `(tau j, tau i)`, which keeps the
/// output set closed under `v -> tau(not v)`), keep the `beam` partial layers with the fewest
/// outputs (ties: more comparators), and stop when no addition helps. `tau = None` adds single
/// comparators.
pub fn beam_layer(
    n: usize,
    base: &[u64],
    beam: usize,
    tau: Option<&[u8]>,
    threads: usize,
) -> Vec<Partial> {
    beam_layer_from(n, base, beam, tau, threads, &[], None)
}

/// [`beam_layer`] that continues a partial layer `start` (already applied to `base`) and, with
/// `group`, only adds comparators between channels of different groups (`group[c] == 0`: any).
pub fn beam_layer_from(
    n: usize,
    base: &[u64],
    beam: usize,
    tau: Option<&[u8]>,
    threads: usize,
    start: &[Comparator],
    group: Option<&[u8]>,
) -> Vec<Partial> {
    let mirror =
        |(i, j): Comparator| -> Option<Comparator> { tau.map(|t| (t[j as usize], t[i as usize])) };
    let mut frontier = vec![Partial {
        layer: start.to_vec(),
        set: base.to_vec(),
    }];
    let mut seen: HashSet<Vec<u64>> = HashSet::new();
    seen.insert(signature(base, n));
    let mut all = frontier.clone();
    loop {
        let jobs: Vec<(usize, Comparator)> = frontier
            .iter()
            .enumerate()
            .flat_map(|(k, p)| {
                let mut used = vec![false; n];
                for &(i, j) in &p.layer {
                    used[i as usize] = true;
                    used[j as usize] = true;
                }
                let mut cands = Vec::new();
                for i in 0..n as u8 {
                    for j in i + 1..n as u8 {
                        if used[i as usize] || used[j as usize] {
                            continue;
                        }
                        if let Some(g) = group {
                            let (gi, gj) = (g[i as usize], g[j as usize]);
                            if gi != 0 && gi == gj {
                                continue;
                            }
                        }
                        if let Some((mi, mj)) = mirror((i, j)) {
                            if (mi, mj) != (i, j) {
                                if mi == i || mi == j || mj == i || mj == j {
                                    continue;
                                }
                                if used[mi as usize] || used[mj as usize] {
                                    continue;
                                }
                                if (mi.min(mj), mi.max(mj)) < (i, j) {
                                    continue; // generate each pair once
                                }
                            }
                        }
                        cands.push((k, (i, j)));
                    }
                }
                cands
            })
            .collect();
        let threads = threads.max(1);
        let chunk = jobs.len().div_ceil(threads).max(1);
        let mut children: Vec<(usize, Partial)> = Vec::new();
        std::thread::scope(|s| {
            let handles: Vec<_> = jobs
                .chunks(chunk)
                .map(|js| {
                    let frontier = &frontier;
                    s.spawn(move || {
                        js.iter()
                            .filter_map(|&(k, c)| {
                                let p = &frontier[k];
                                let mut add = vec![c];
                                if let Some(m) = mirror(c) {
                                    if m != c {
                                        add.push(m);
                                    }
                                }
                                let set = apply_layer(&p.set, &add);
                                if set.len() >= p.set.len() {
                                    return None;
                                }
                                let mut layer = p.layer.clone();
                                layer.extend(add);
                                layer.sort_unstable();
                                Some((set.len(), Partial { layer, set }))
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            for h in handles {
                children.extend(h.join().unwrap());
            }
        });
        if children.is_empty() {
            break;
        }
        children.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then(b.1.layer.len().cmp(&a.1.layer.len()))
                .then(a.1.layer.cmp(&b.1.layer))
        });
        let mut next = Vec::new();
        for (_, p) in children {
            if next.len() >= beam {
                break;
            }
            let sig = signature(&p.set, n);
            if seen.insert(sig) {
                next.push(p);
            }
        }
        if next.is_empty() {
            break;
        }
        all.extend(next.iter().cloned());
        frontier = next;
    }
    all.sort_by(|a, b| {
        a.set
            .len()
            .cmp(&b.set.len())
            .then(b.layer.len().cmp(&a.layer.len()))
    });
    all.truncate(beam);
    all
}

/// A channel permutation `perm[old] = new` that puts channels which are usually 0 on top, so
/// vectors get long runs of leading zeros / trailing ones (small windows). With `tau`
/// (an involution on the channels under which the set is closed up to complement), each pair
/// `{c, tau(c)}` is mapped to a mirror pair `{p, n-1-p}`, so a reflection-symmetric suffix on the
/// new channels is a `tau`-symmetric suffix on the old ones.
pub fn window_permutation(set: &[u64], n: usize, tau: Option<&[u8]>) -> Vec<u8> {
    let mut col = vec![0u64; n];
    for &v in set {
        for (c, s) in col.iter_mut().enumerate() {
            *s += (v >> c) & 1;
        }
    }
    let mut perm = vec![0u8; n];
    if let Some(tau) = tau {
        let mut pairs: Vec<(u64, usize, usize)> = (0..n)
            .filter(|&c| (tau[c] as usize) > c)
            .map(|c| {
                let m = tau[c] as usize;
                if col[c] <= col[m] {
                    (col[c], c, m)
                } else {
                    (col[m], m, c)
                }
            })
            .collect();
        pairs.sort_unstable();
        for (pos, &(_, top, bot)) in pairs.iter().enumerate() {
            perm[top] = pos as u8;
            perm[bot] = (n - 1 - pos) as u8;
        }
        let fixed: Vec<usize> = (0..n).filter(|&c| tau[c] as usize == c).collect();
        assert!(
            fixed.len() <= n % 2,
            "mirror involution may fix at most n % 2 channels"
        );
        if let Some(&f) = fixed.first() {
            perm[f] = (n / 2) as u8;
        }
    } else {
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by_key(|&c| (col[c], c));
        for (pos, &c) in order.iter().enumerate() {
            perm[c] = pos as u8;
        }
    }
    perm
}

/// The reflection `c -> n-1-c`.
pub fn reflection(n: usize) -> Vec<u8> {
    (0..n).map(|c| (n - 1 - c) as u8).collect()
}

/// `set` together with `tau(not v)` for each of its vectors. A `tau`-symmetric suffix sorts `v`
/// iff it sorts `tau(not v)`, so for symmetric suffixes this closure is an equivalent (not a
/// weaker) requirement. Used after fixing input channels, which breaks closure.
pub fn close_under(set: &[u64], n: usize, tau: &[u8]) -> VecSet {
    let mask = if n == 64 { !0 } else { (1u64 << n) - 1 };
    let mut out: Vec<u64> = set.to_vec();
    out.extend(set.iter().map(|&v| {
        let c = !v & mask;
        let mut w = 0u64;
        for (k, &t) in tau.iter().enumerate() {
            w |= ((c >> k) & 1) << t;
        }
        w
    }));
    out.sort_unstable();
    out.dedup();
    out
}

/// Parse `c=1,d=0`: input channel `c` fixed to 1 (`+inf`), `d` to 0 (`-inf`).
pub fn parse_fixed(spec: &str, n: usize) -> Result<Vec<(usize, bool)>, String> {
    let mut out: Vec<(usize, bool)> = Vec::new();
    for part in spec.split(',').filter(|p| !p.is_empty()) {
        let (c, v) = part
            .split_once('=')
            .ok_or_else(|| format!("bad --fix item {part:?} (want c=0 or c=1)"))?;
        let c: usize = c.parse().map_err(|_| format!("bad channel in {part:?}"))?;
        let v = match v {
            "0" => false,
            "1" => true,
            _ => return Err(format!("bad value in {part:?}")),
        };
        if c >= n || out.iter().any(|&(f, _)| f == c) {
            return Err(format!("channel {c} out of range or repeated"));
        }
        out.push((c, v));
    }
    Ok(out)
}

/// Whether `set` is closed under `v -> tau(not v)` (needed for a `tau`-symmetric suffix).
pub fn closed_under(set: &[u64], n: usize, tau: &[u8]) -> bool {
    let mask = if n == 64 { !0 } else { (1u64 << n) - 1 };
    let look: HashSet<u64> = set.iter().copied().collect();
    set.iter().all(|&v| {
        let c = !v & mask;
        let mut w = 0u64;
        for (k, &t) in tau.iter().enumerate() {
            w |= ((c >> k) & 1) << t;
        }
        look.contains(&w)
    })
}

/// Involutions of a `2^d`-channel hypercube prefix of the form `c -> sigma(c) xor (2^d - 1)`,
/// one per conjugacy type of the bit permutation `sigma` (identity, one transposition, two
/// transpositions, ...). All of them map the hypercube's output set to its complement.
pub fn hypercube_involutions(d: u32) -> Vec<(String, Vec<u8>)> {
    let n = 1usize << d;
    let mut out = Vec::new();
    for swaps in 0..=(d as usize / 2) {
        let mut sigma: Vec<u32> = (0..d).collect();
        for s in 0..swaps {
            sigma.swap(2 * s, 2 * s + 1);
        }
        let tau: Vec<u8> = (0..n)
            .map(|c| {
                let mut x = 0usize;
                for (k, &sk) in sigma.iter().enumerate() {
                    x |= ((c >> sk) & 1) << k;
                }
                (x ^ (n - 1)) as u8
            })
            .collect();
        out.push((format!("swap{swaps}"), tau));
    }
    out
}

/// Permute the channels of every vector: bit `c` moves to bit `perm[c]`.
pub fn permute_set(set: &[u64], perm: &[u8]) -> VecSet {
    let mut out: Vec<u64> = set
        .iter()
        .map(|&v| {
            let mut w = 0u64;
            for (c, &p) in perm.iter().enumerate() {
                w |= ((v >> c) & 1) << p;
            }
            w
        })
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// Options for [`encode`].
#[derive(Clone, Debug)]
pub struct EncodeOptions {
    /// Suffix depth (layers to find).
    pub depth: usize,
    /// Require a reflection-symmetric suffix and keep one vector per dual pair.
    pub symmetric: bool,
    /// Last layer: adjacent comparators only, no two adjacent idle channels; penultimate layer:
    /// span at most 3 with the side conditions of Codish et al. (JCSS 2019, Cor. 2 and Lemma 7).
    pub end_constraints: bool,
    /// Also add the 0-propagating half of the comparator semantics (full equivalence).
    pub both_directions: bool,
    /// With `symmetric`, keep only one vector of each dual pair (sound for symmetric suffixes).
    pub dual_reduction: bool,
    /// Channels (in suffix order) the first suffix layer may not use. Set to the channels of a
    /// partial last prefix layer, so that the solver completes that layer instead of adding one
    /// (`--merge-last`). Empty: no restriction.
    pub first_blocked: Vec<bool>,
    /// Group id per suffix channel (0 = none): the first suffix layer may not compare two
    /// channels of the same nonzero group (`--first-nowithin`). Empty: no restriction.
    pub first_group: Vec<u8>,
    /// With `symmetric`, only the first `sym_layers` suffix layers are tied to their mirror
    /// images; later layers are free (`--sym-layers K`). Dual reduction is then off, since an
    /// asymmetric layer no longer sorts `v` and its dual together. `None`: every layer.
    pub sym_layers: Option<usize>,
}

/// A CNF formula with the comparator-variable map needed to decode models.
pub struct Cnf {
    /// Number of variables.
    pub vars: u32,
    /// Clauses, each terminated by 0 in `lits`.
    pub lits: Vec<i32>,
    /// Number of clauses.
    pub clauses: usize,
    /// `(layer, i, j, var)` for every comparator variable (mirrors share a variable).
    pub gmap: Vec<(usize, u8, u8, u32)>,
    /// Number of vectors encoded (after dual reduction).
    pub vectors: usize,
    /// Sum of window sizes over encoded vectors.
    pub window_total: usize,
    /// `(vector, first clause index)` for every encoded vector, in clause order. Each vector's
    /// clauses run up to the next entry's start (or the end); the clauses before the first entry
    /// constrain the network alone. Used to add vectors lazily (counterexample-guided solving).
    pub groups: Vec<(u64, usize)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum L {
    T,
    F,
    V(i32),
}
impl L {
    fn neg(self) -> L {
        match self {
            L::T => L::F,
            L::F => L::T,
            L::V(v) => L::V(-v),
        }
    }
}

struct Builder {
    vars: u32,
    lits: Vec<i32>,
    clauses: usize,
}
impl Builder {
    fn var(&mut self) -> i32 {
        self.vars += 1;
        self.vars as i32
    }
    fn clause(&mut self, c: &[L]) {
        let start = self.lits.len();
        for &l in c {
            match l {
                L::T => {
                    self.lits.truncate(start);
                    return;
                }
                L::F => {}
                L::V(v) => self.lits.push(v),
            }
        }
        if self.lits.len() == start {
            // empty clause: formula is UNSAT; keep a contradiction explicit
            let v = self.var();
            self.lits.extend([v, 0, -v, 0]);
            self.clauses += 2;
            return;
        }
        self.lits.push(0);
        self.clauses += 1;
    }
    /// at most one of `xs` (sequential counter for long lists)
    fn amo(&mut self, xs: &[i32]) {
        if xs.len() <= 5 {
            for a in 0..xs.len() {
                for b in a + 1..xs.len() {
                    self.clause(&[L::V(-xs[a]), L::V(-xs[b])]);
                }
            }
            return;
        }
        let s: Vec<i32> = (0..xs.len() - 1).map(|_| self.var()).collect();
        self.clause(&[L::V(-xs[0]), L::V(s[0])]);
        for k in 1..xs.len() - 1 {
            self.clause(&[L::V(-xs[k]), L::V(s[k])]);
            self.clause(&[L::V(-s[k - 1]), L::V(s[k])]);
            self.clause(&[L::V(-xs[k]), L::V(-s[k - 1])]);
        }
        self.clause(&[L::V(-xs[xs.len() - 1]), L::V(-s[xs.len() - 2])]);
    }
}

/// Encode "a comparator network of `opts.depth` layers sorts every vector in `set`" (vectors
/// are already in the channel order the suffix works in).
#[allow(clippy::needless_range_loop)]
pub fn encode(set: &[u64], n: usize, opts: &EncodeOptions) -> Cnf {
    let d = opts.depth;
    let r = |c: usize| n - 1 - c;
    let mut b = Builder {
        vars: 0,
        lits: Vec::new(),
        clauses: 0,
    };
    // comparator variables
    let allowed = |k: usize, i: usize, j: usize| -> bool {
        if k == 0
            && !opts.first_blocked.is_empty()
            && (opts.first_blocked[i] || opts.first_blocked[j])
        {
            return false;
        }
        if k == 0 && !opts.first_group.is_empty() {
            let g = opts.first_group[i];
            if g != 0 && g == opts.first_group[j] {
                return false;
            }
        }
        if !opts.end_constraints {
            return true;
        }
        if k + 1 == d {
            j == i + 1
        } else if k + 2 == d {
            j - i <= 3
        } else {
            true
        }
    };
    let mut g = vec![vec![vec![0i32; n]; n]; d];
    let mut gmap = Vec::new();
    for (k, gk) in g.iter_mut().enumerate() {
        for i in 0..n {
            for j in i + 1..n {
                if !allowed(k, i, j) {
                    continue;
                }
                let (mi, mj) = (r(j), r(i));
                if opts.symmetric && opts.sym_layers.is_none_or(|s| k < s) && (mi, mj) < (i, j) {
                    gk[i][j] = gk[mi][mj];
                } else {
                    let v = b.var();
                    gk[i][j] = v;
                }
                gmap.push((k, i as u8, j as u8, gk[i][j] as u32));
            }
        }
    }
    let gl = |k: usize, i: usize, j: usize| -> L {
        let v = g[k][i.min(j)][i.max(j)];
        if v == 0 { L::F } else { L::V(v) }
    };
    // one comparator per channel per layer
    for k in 0..d {
        for c in 0..n {
            let mut xs: Vec<i32> = (0..n)
                .filter(|&o| o != c)
                .filter_map(|o| match gl(k, c, o) {
                    L::V(v) => Some(v),
                    _ => None,
                })
                .collect();
            let before = xs.len();
            xs.sort_unstable();
            xs.dedup();
            if xs.len() < before {
                // a shared mirror variable touches c twice (odd n, middle channel): forbid it
                let mut seen = HashSet::new();
                for o in (0..n).filter(|&o| o != c) {
                    if let L::V(v) = gl(k, c, o) {
                        if !seen.insert(v) {
                            b.clause(&[L::V(-v)]);
                        }
                    }
                }
            }
            b.amo(&xs);
        }
    }
    // oneDown[k][i][e] <-> exists comparator (i, l) at layer k with i < l <= e
    // oneUp[k][s][c]   <-> exists comparator (l, c) at layer k with s <= l < c
    let mut od = vec![vec![vec![L::F; n]; n]; d];
    let mut ou = vec![vec![vec![L::F; n]; n]; d];
    for k in 0..d {
        for i in 0..n {
            let mut prev = L::F;
            for e in i + 1..n {
                let gi = gl(k, i, e);
                let cur = match (prev, gi) {
                    (L::F, x) => x,
                    (p, L::F) => p,
                    (p, x) => {
                        let v = b.var();
                        // v <-> p or x
                        b.clause(&[L::V(-v), p, x]);
                        b.clause(&[p.neg(), L::V(v)]);
                        b.clause(&[x.neg(), L::V(v)]);
                        L::V(v)
                    }
                };
                od[k][i][e] = cur;
                prev = cur;
            }
        }
        if opts.both_directions {
            for c in 0..n {
                let mut prev = L::F;
                for s in (0..c).rev() {
                    let gi = gl(k, s, c);
                    let cur = match (prev, gi) {
                        (L::F, x) => x,
                        (p, L::F) => p,
                        (p, x) => {
                            let v = b.var();
                            b.clause(&[L::V(-v), p, x]);
                            b.clause(&[p.neg(), L::V(v)]);
                            b.clause(&[x.neg(), L::V(v)]);
                            L::V(v)
                        }
                    };
                    ou[k][s][c] = cur;
                    prev = cur;
                }
            }
        }
    }
    // end constraints
    if opts.end_constraints && d >= 1 {
        let k = d - 1;
        for i in 0..n.saturating_sub(1) {
            // channels i and i+1 are not both idle in the last layer
            let mut c = vec![gl(k, i, i + 1)];
            if i >= 1 {
                c.push(gl(k, i - 1, i));
            }
            if i + 2 < n {
                c.push(gl(k, i + 1, i + 2));
            }
            b.clause(&c);
        }
        if d >= 2 {
            let p = d - 2;
            for i in 0..n {
                if i + 2 < n {
                    b.clause(&[gl(p, i, i + 2).neg(), gl(k, i, i + 1), gl(k, i + 1, i + 2)]);
                }
                if i + 3 < n {
                    b.clause(&[gl(p, i, i + 3).neg(), gl(k, i, i + 1)]);
                    b.clause(&[gl(p, i, i + 3).neg(), gl(k, i + 2, i + 3)]);
                }
            }
        }
    }
    // vectors
    let mut vecs: Vec<u64> = set
        .iter()
        .copied()
        .filter(|&v| !is_sorted_vec(v, n))
        .collect();
    if opts.symmetric && opts.dual_reduction && opts.sym_layers.is_none_or(|s| s >= d) {
        vecs.retain(|&v| v <= dual(v, n));
    }
    let mut window_total = 0;
    let mut groups = Vec::with_capacity(vecs.len());
    for &v in &vecs {
        let w = v.count_ones() as usize;
        let lo = v.trailing_zeros() as usize; // leading zeros = lowest channels
        let hi = n - 1 - (!v << (64 - n)).leading_zeros() as usize; // last channel before trailing ones
        if lo > hi {
            continue;
        }
        window_total += hi - lo + 1;
        groups.push((v, b.clauses));
        let mut x: Vec<L> = (0..n)
            .map(|c| if (v >> c) & 1 == 1 { L::T } else { L::F })
            .collect();
        for k in 0..d {
            let last = k + 1 == d;
            let y: Vec<L> = (0..n)
                .map(|c| {
                    if c < lo {
                        L::F
                    } else if c > hi {
                        L::T
                    } else if last {
                        if c < n - w { L::F } else { L::T }
                    } else {
                        L::V(b.var())
                    }
                })
                .collect();
            for i in lo..=hi {
                for j in i + 1..=hi {
                    let gv = gl(k, i, j);
                    if gv == L::F {
                        continue;
                    }
                    // 1s forward
                    b.clause(&[gv.neg(), x[i].neg(), x[j].neg(), y[i]]);
                    b.clause(&[gv.neg(), x[i].neg(), y[j]]);
                    if opts.both_directions {
                        b.clause(&[gv.neg(), x[i], y[i].neg()]);
                        b.clause(&[gv.neg(), x[j], y[i].neg()]);
                        b.clause(&[gv.neg(), x[i], x[j], y[j].neg()]);
                    }
                }
            }
            for c in lo..=hi {
                let down = if c < hi { od[k][c][hi] } else { L::F };
                b.clause(&[x[c].neg(), down, y[c]]);
                if opts.both_directions {
                    let up = if c > lo { ou[k][lo][c] } else { L::F };
                    b.clause(&[x[c], up, y[c].neg()]);
                }
            }
            x = y;
        }
    }
    Cnf {
        vars: b.vars,
        lits: b.lits,
        clauses: b.clauses,
        gmap,
        vectors: vecs.len(),
        window_total,
        groups,
    }
}

impl Cnf {
    /// DIMACS text.
    pub fn dimacs(&self) -> String {
        let mut s = String::with_capacity(self.lits.len() * 7 + 64);
        let _ = writeln!(s, "p cnf {} {}", self.vars, self.clauses);
        for &l in &self.lits {
            if l == 0 {
                s.push_str("0\n");
            } else {
                let _ = write!(s, "{l} ");
            }
        }
        s
    }
    /// Decode the suffix layers from the set of true variables.
    pub fn decode(&self, depth: usize, n: usize, truth: &HashSet<i32>) -> Network {
        let mut layers = vec![Vec::new(); depth];
        for &(k, i, j, v) in &self.gmap {
            if truth.contains(&(v as i32)) {
                layers[k].push((i, j));
            }
        }
        for l in layers.iter_mut() {
            l.sort_unstable();
        }
        Network::from_layers(n, layers).expect("model decodes to a valid suffix")
    }
}

/// Inverse of a permutation.
pub fn invert(perm: &[u8]) -> Vec<u8> {
    let mut inv = vec![0u8; perm.len()];
    for (c, &p) in perm.iter().enumerate() {
        inv[p as usize] = c as u8;
    }
    inv
}

/// Glue a prefix (original channels) and a suffix found on permuted channels into one standard
/// network: relabel the prefix by `perm`, append the suffix, untangle.
pub fn assemble(prefix: &Network, perm: &[u8], suffix: &Network) -> Network {
    prefix.relabel(perm).then(suffix).untangle()
}

pub mod cli;

#[cfg(test)]
mod fixed_tests {
    use super::*;
    use crate::network::batcher_odd_even;

    #[test]
    fn outputs_fixed_matches_brute_force() {
        let full = batcher_odd_even(10);
        let net = Network::from_layers(10, full.layers()[..4].to_vec()).unwrap();
        for fixed in [
            vec![],
            vec![(3, true)],
            vec![(0, false), (9, true)],
            vec![(5, true), (2, true)],
        ] {
            let mut want: Vec<u64> = (0..1u64 << 10)
                .filter(|&v| fixed.iter().all(|&(c, b)| ((v >> c) & 1 == 1) == b))
                .map(|v| net.apply_bits(v))
                .collect();
            want.sort_unstable();
            want.dedup();
            assert_eq!(outputs_fixed(&net, &fixed), want, "{fixed:?}");
        }
        let t = reflection(10);
        let o = outputs_fixed(&net, &[(3, true)]);
        let c = close_under(&o, 10, &t);
        assert!(closed_under(&c, 10, &t) && c.len() >= o.len());
        assert_eq!(
            parse_fixed("3=1,0=0", 10).unwrap(),
            vec![(3, true), (0, false)]
        );
        assert!(parse_fixed("3=1,3=0", 10).is_err());
    }

    fn opts(depth: usize) -> EncodeOptions {
        EncodeOptions {
            depth,
            symmetric: true,
            end_constraints: true,
            both_directions: false,
            dual_reduction: true,
            first_blocked: Vec::new(),
            first_group: Vec::new(),
            sym_layers: None,
        }
    }

    #[test]
    fn first_blocked_and_sym_layers() {
        let n = 8;
        let set = outputs(&green(3));
        let mut o = opts(4);
        let mut blocked = vec![false; n];
        for c in [0, 3, 4, 7] {
            blocked[c] = true;
        }
        o.first_blocked = blocked.clone();
        let cnf = encode(&set, n, &o);
        for &(k, i, j, _) in &cnf.gmap {
            assert!(k > 0 || !(blocked[i as usize] || blocked[j as usize]));
        }
        // fully symmetric: every layer shares mirror variables and duals are merged
        let full = encode(&set, n, &opts(4));
        let shared = |c: &Cnf, layer: usize| {
            let vars: HashSet<u32> = c
                .gmap
                .iter()
                .filter(|g| g.0 == layer)
                .map(|g| g.3)
                .collect();
            vars.len() < c.gmap.iter().filter(|g| g.0 == layer).count()
        };
        assert!((0..4).all(|k| shared(&full, k)));
        let mut half = opts(4);
        half.sym_layers = Some(2);
        let part = encode(&set, n, &half);
        assert!(shared(&part, 0) && shared(&part, 1));
        assert!(!shared(&part, 2) && !shared(&part, 3));
        assert!(
            part.vectors > full.vectors,
            "no dual reduction with free layers"
        );
    }

    #[test]
    fn group_restrictions() {
        let n = 8;
        let g: Vec<u8> = (0..n)
            .map(|c| if c < 2 || c >= 6 { 1 } else { 2 })
            .collect();
        let cross = |i: u8, j: u8| g[i as usize] != g[j as usize];
        // encoder: first suffix layer compares only channels of different groups
        let set = outputs(&green(2));
        let mut o = opts(4);
        o.first_group = g.clone();
        let cnf = encode(&set, n, &o);
        assert!(
            cnf.gmap
                .iter()
                .filter(|x| x.0 == 0)
                .all(|&(_, i, j, _)| cross(i, j))
        );
        assert!(cnf.gmap.iter().any(|&(k, i, j, _)| k > 0 && !cross(i, j)));
        // greedy beam: continues the given partial layer and adds crossing comparators only
        let all: Vec<u64> = (0..1u64 << n).collect();
        let start = vec![(0u8, 7u8)];
        let base = apply_layer(&all, &start);
        let refl = reflection(n);
        let res = beam_layer_from(n, &base, 8, Some(&refl), 1, &start, Some(&g));
        assert!(res.len() > 1);
        for p in &res {
            assert!(start.iter().all(|c| p.layer.contains(c)));
            assert!(
                p.layer
                    .iter()
                    .filter(|c| !start.contains(c))
                    .all(|&(i, j)| cross(i, j))
            );
        }
    }

    #[test]
    fn groups_partition_vector_clauses() {
        let n = 8;
        let set = outputs(&green(3));
        let cnf = encode(&set, n, &opts(4));
        assert_eq!(cnf.groups.len(), cnf.vectors);
        assert!(cnf.groups[0].1 > 0, "network-only clauses come first");
        assert!(cnf.groups.windows(2).all(|w| w[0].1 < w[1].1));
        assert!(cnf.groups.last().unwrap().1 < cnf.clauses);
        assert!(
            cnf.groups
                .iter()
                .all(|&(v, _)| set.contains(&v) && !is_sorted_vec(v, n))
        );
    }
}
