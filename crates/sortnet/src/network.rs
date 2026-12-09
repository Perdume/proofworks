//! Comparator networks: representation, text format, and structural transforms.
//!
//! A network on `n` channels is a list of layers; each layer is a list of comparators
//! `(i, j)`. A *standard* comparator has `i < j` and moves the minimum to channel `i`.
//! A *generalized* comparator has `i > j` (minimum still goes to `i`); such networks
//! appear when a search relabels channels and are turned back into standard ones with
//! [`Network::untangle`].
//!
//! Text format (the one used by Dobbelaere's table and by `networks/*.txt`): one layer per
//! line, `[(0,1),(2,3)]`. Blank lines and lines starting with `#` are ignored.

use std::fmt;

/// A comparator `(i, j)`: after it, channel `i` holds `min` and channel `j` holds `max`.
pub type Comparator = (u8, u8);

/// Errors from building or parsing a network (fields name the offending layer, comparator,
/// channel or input line).
#[allow(missing_docs)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetworkError {
    /// A comparator names a channel `>= n`.
    ChannelOutOfRange {
        layer: usize,
        comparator: Comparator,
        n: usize,
    },
    /// A comparator connects a channel to itself.
    SelfLoop { layer: usize, channel: u8 },
    /// A channel is used twice inside one layer.
    ChannelReused { layer: usize, channel: u8 },
    /// The text could not be parsed.
    Parse { line: usize, message: String },
    /// More channels than this crate supports (255).
    TooManyChannels(usize),
}

impl fmt::Display for NetworkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NetworkError::ChannelOutOfRange {
                layer,
                comparator,
                n,
            } => write!(
                f,
                "layer {layer}: comparator ({},{}) out of range for {n} channels",
                comparator.0, comparator.1
            ),
            NetworkError::SelfLoop { layer, channel } => {
                write!(
                    f,
                    "layer {layer}: comparator connects channel {channel} to itself"
                )
            }
            NetworkError::ChannelReused { layer, channel } => {
                write!(f, "layer {layer}: channel {channel} used twice")
            }
            NetworkError::Parse { line, message } => write!(f, "line {line}: {message}"),
            NetworkError::TooManyChannels(n) => write!(f, "{n} channels (max 255)"),
        }
    }
}

impl std::error::Error for NetworkError {}

/// A layered comparator network.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Network {
    n: usize,
    layers: Vec<Vec<Comparator>>,
}

impl fmt::Debug for Network {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Network(n={}, depth={}, size={})",
            self.n,
            self.depth(),
            self.size()
        )
    }
}

impl Network {
    /// An empty network on `n` channels.
    pub fn empty(n: usize) -> Self {
        Network {
            n,
            layers: Vec::new(),
        }
    }

    /// Build a network from layers, checking that every layer is a partial matching.
    pub fn from_layers(n: usize, layers: Vec<Vec<Comparator>>) -> Result<Self, NetworkError> {
        if n > 255 {
            return Err(NetworkError::TooManyChannels(n));
        }
        for (l, layer) in layers.iter().enumerate() {
            let mut seen = vec![false; n];
            for &(i, j) in layer {
                if i as usize >= n || j as usize >= n {
                    return Err(NetworkError::ChannelOutOfRange {
                        layer: l,
                        comparator: (i, j),
                        n,
                    });
                }
                if i == j {
                    return Err(NetworkError::SelfLoop {
                        layer: l,
                        channel: i,
                    });
                }
                for c in [i, j] {
                    if seen[c as usize] {
                        return Err(NetworkError::ChannelReused {
                            layer: l,
                            channel: c,
                        });
                    }
                    seen[c as usize] = true;
                }
            }
        }
        Ok(Network { n, layers })
    }

    /// Build a network from a flat comparator sequence, packing each comparator into the
    /// earliest layer after the last layer that touches either of its channels (ASAP).
    pub fn from_comparators(n: usize, comparators: &[Comparator]) -> Result<Self, NetworkError> {
        let mut ready = vec![0usize; n.max(1)];
        let mut layers: Vec<Vec<Comparator>> = Vec::new();
        for &(i, j) in comparators {
            if i as usize >= n || j as usize >= n {
                return Err(NetworkError::ChannelOutOfRange {
                    layer: layers.len(),
                    comparator: (i, j),
                    n,
                });
            }
            let l = ready[i as usize].max(ready[j as usize]);
            if l == layers.len() {
                layers.push(Vec::new());
            }
            layers[l].push((i, j));
            ready[i as usize] = l + 1;
            ready[j as usize] = l + 1;
        }
        Network::from_layers(n, layers)
    }

    /// Parse the bracketed text format. `n` is inferred as `1 + max channel` unless given.
    pub fn parse(text: &str, n: Option<usize>) -> Result<Self, NetworkError> {
        let mut layers = Vec::new();
        let mut max_ch = 0usize;
        for (ln, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut layer = Vec::new();
            let bytes = line.as_bytes();
            let mut k = 0;
            let mut nums: Vec<usize> = Vec::new();
            while k < bytes.len() {
                let b = bytes[k];
                if b.is_ascii_digit() {
                    let mut v = 0usize;
                    while k < bytes.len() && bytes[k].is_ascii_digit() {
                        v = v * 10 + (bytes[k] - b'0') as usize;
                        if v > 1 << 20 {
                            return Err(NetworkError::Parse {
                                line: ln + 1,
                                message: "number too large".into(),
                            });
                        }
                        k += 1;
                    }
                    nums.push(v);
                    continue;
                }
                match b {
                    b'[' | b']' | b',' | b' ' | b'\t' | b'(' => {}
                    b')' => {
                        if nums.len() != 2 {
                            return Err(NetworkError::Parse {
                                line: ln + 1,
                                message: "comparator must have exactly two channels".into(),
                            });
                        }
                        let (i, j) = (nums[0], nums[1]);
                        if i > 254 || j > 254 {
                            return Err(NetworkError::TooManyChannels(i.max(j) + 1));
                        }
                        max_ch = max_ch.max(i).max(j);
                        layer.push((i as u8, j as u8));
                        nums.clear();
                    }
                    _ => {
                        return Err(NetworkError::Parse {
                            line: ln + 1,
                            message: format!("unexpected character {:?}", b as char),
                        });
                    }
                }
                k += 1;
            }
            if !nums.is_empty() {
                return Err(NetworkError::Parse {
                    line: ln + 1,
                    message: "dangling number".into(),
                });
            }
            layers.push(layer);
        }
        let n = n.unwrap_or(if layers.iter().all(|l| l.is_empty()) {
            0
        } else {
            max_ch + 1
        });
        Network::from_layers(n, layers)
    }

    /// Number of channels.
    pub fn channels(&self) -> usize {
        self.n
    }
    /// Number of layers.
    pub fn depth(&self) -> usize {
        self.layers.len()
    }
    /// Number of comparators.
    pub fn size(&self) -> usize {
        self.layers.iter().map(Vec::len).sum()
    }
    /// The layers.
    pub fn layers(&self) -> &[Vec<Comparator>] {
        &self.layers
    }
    /// All comparators in order.
    pub fn comparators(&self) -> impl Iterator<Item = Comparator> + '_ {
        self.layers.iter().flatten().copied()
    }

    /// True when every comparator is standard (`i < j`).
    pub fn is_standard(&self) -> bool {
        self.comparators().all(|(i, j)| i < j)
    }

    /// Append the layers of `other` (same channel count).
    pub fn then(&self, other: &Network) -> Network {
        assert_eq!(self.n, other.n, "channel counts differ");
        let mut layers = self.layers.clone();
        layers.extend(other.layers.iter().cloned());
        Network { n: self.n, layers }
    }

    /// Drop empty layers.
    pub fn compact(mut self) -> Network {
        self.layers.retain(|l| !l.is_empty());
        self
    }

    /// Mirror image: channel `c` becomes `n-1-c`, so `(i, j)` becomes `(n-1-j, n-1-i)`.
    pub fn reflect(&self) -> Network {
        let r = |c: u8| (self.n - 1 - c as usize) as u8;
        let layers = self
            .layers
            .iter()
            .map(|l| {
                let mut v: Vec<Comparator> = l.iter().map(|&(i, j)| (r(j), r(i))).collect();
                v.sort_unstable();
                v
            })
            .collect();
        Network { n: self.n, layers }
    }

    /// True when the network equals its mirror image layer by layer.
    pub fn is_reflection_symmetric(&self) -> bool {
        let norm = |net: &Network| -> Vec<Vec<Comparator>> {
            net.layers
                .iter()
                .map(|l| {
                    let mut v = l.clone();
                    v.sort_unstable();
                    v
                })
                .collect()
        };
        norm(self) == norm(&self.reflect())
    }

    /// Relabel channels: comparator `(i, j)` becomes `(p[i], p[j])` (may become generalized).
    pub fn relabel(&self, p: &[u8]) -> Network {
        assert_eq!(p.len(), self.n);
        let layers = self
            .layers
            .iter()
            .map(|l| {
                l.iter()
                    .map(|&(i, j)| (p[i as usize], p[j as usize]))
                    .collect()
            })
            .collect();
        Network { n: self.n, layers }
    }

    /// Turn a generalized sorting network into a standard one with the same layers and size
    /// (Knuth, TAOCP 5.3.4 exercise 16): at the first reversed comparator `(i, j)`, `i > j`,
    /// make it `(j, i)` and swap `i` and `j` in every later comparator; repeat.
    pub fn untangle(&self) -> Network {
        let mut layers = self.layers.clone();
        for l in 0..layers.len() {
            for k in 0..layers[l].len() {
                let (i, j) = layers[l][k];
                if i > j {
                    layers[l][k] = (j, i);
                    let swap = |c: &mut u8| {
                        if *c == i {
                            *c = j
                        } else if *c == j {
                            *c = i
                        }
                    };
                    for (ll, layer) in layers.iter_mut().enumerate().skip(l) {
                        let start = if ll == l { k + 1 } else { 0 };
                        for cmp in layer.iter_mut().skip(start) {
                            swap(&mut cmp.0);
                            swap(&mut cmp.1);
                        }
                    }
                }
            }
        }
        for l in layers.iter_mut() {
            l.sort_unstable();
        }
        Network { n: self.n, layers }
    }

    /// Remove comparators listed by flat index (as reported by the verifier's
    /// never-swapping set), then drop empty layers.
    pub fn without(&self, flat_indices: &[usize]) -> Network {
        let mut idx = 0usize;
        let mut layers = Vec::with_capacity(self.layers.len());
        for l in &self.layers {
            let mut nl = Vec::with_capacity(l.len());
            for &c in l {
                if !flat_indices.contains(&idx) {
                    nl.push(c);
                }
                idx += 1;
            }
            layers.push(nl);
        }
        Network { n: self.n, layers }.compact()
    }

    /// Apply the network to a slice of keys (generic, branchy reference implementation).
    pub fn apply<T: PartialOrd + Copy>(&self, keys: &mut [T]) {
        assert!(keys.len() >= self.n);
        for (i, j) in self.comparators() {
            let (a, b) = (keys[i as usize], keys[j as usize]);
            if b < a {
                keys[i as usize] = b;
                keys[j as usize] = a;
            }
        }
    }

    /// Apply the network to one 0-1 vector packed in a `u64` (bit `c` = channel `c`).
    pub fn apply_bits(&self, mut v: u64) -> u64 {
        for (i, j) in self.comparators() {
            let (bi, bj) = ((v >> i) & 1, (v >> j) & 1);
            if bi == 1 && bj == 0 {
                v ^= (1u64 << i) | (1u64 << j);
            }
        }
        v
    }

    /// Remove input channels fixed to `+inf` (`true`) or `-inf` (`false`) from a standard network
    /// that sorts every input with those values, giving a standard network on `n - k` channels
    /// with no more layers or comparators. A comparator meeting an infinite value either does
    /// nothing or only moves the other key to the other wire; the move is absorbed by relabeling
    /// the rest of the network, and the generalized result is untangled. Returns `None` if the
    /// infinite values do not end on the extreme channels (then `self` does not sort those
    /// inputs). The caller still has to verify the result.
    pub fn remove_fixed_channels(&self, fixed: &[(usize, bool)]) -> Option<Network> {
        assert!(self.is_standard());
        let n = self.n;
        // rank of the content held by each working channel: 0 = -inf, 1 = key, 2 = +inf
        let mut rank = vec![1u8; n];
        for &(c, v) in fixed {
            rank[c] = if v { 2 } else { 0 };
        }
        // lab[x] = working channel holding what channel x of `self` holds now
        let mut lab: Vec<u8> = (0..n as u8).collect();
        let mut layers = Vec::with_capacity(self.layers.len());
        for l in &self.layers {
            let mut nl = Vec::new();
            for &(a, b) in l {
                let (i, j) = (lab[a as usize], lab[b as usize]); // min -> a, max -> b
                let (ri, rj) = (rank[i as usize], rank[j as usize]);
                if ri == 1 && rj == 1 {
                    nl.push((i, j));
                } else if ri > rj {
                    // the contents trade wires: keep them where they are, rename instead
                    lab.swap(a as usize, b as usize);
                }
            }
            layers.push(nl);
        }
        // channel x of `self` ends on working channel lab[x]; relabel back so outputs line up
        let mut inv = vec![0u8; n];
        for (x, &w) in lab.iter().enumerate() {
            inv[w as usize] = x as u8;
        }
        let lo = fixed.iter().filter(|f| !f.1).count();
        let hi = n - fixed.iter().filter(|f| f.1).count();
        for w in 0..n {
            let end = inv[w] as usize;
            let ok = match rank[w] {
                0 => end < lo,
                2 => end >= hi,
                _ => (lo..hi).contains(&end),
            };
            if !ok {
                return None;
            }
        }
        let layers = layers
            .into_iter()
            .map(|l| {
                l.into_iter()
                    .map(|(i, j)| (inv[i as usize] - lo as u8, inv[j as usize] - lo as u8))
                    .collect()
            })
            .collect();
        Some(Network { n: hi - lo, layers }.untangle().compact())
    }

    /// Remove the bottom channel (`bottom = true`, fixed to `+inf`) or the top channel (fixed to
    /// `-inf`). In a standard network an extreme value on an extreme channel never moves, so every
    /// comparator touching that channel is a no-op: the result sorts `n-1` keys whenever `self`
    /// sorts `n`, with no more layers. Panics on generalized networks.
    pub fn drop_extreme_channel(&self, bottom: bool) -> Network {
        assert!(self.n >= 1 && self.is_standard());
        let gone = if bottom { self.n - 1 } else { 0 } as u8;
        let shift = if bottom { 0 } else { 1 };
        let layers = self
            .layers
            .iter()
            .map(|l| {
                l.iter()
                    .filter(|&&(i, j)| i != gone && j != gone)
                    .map(|&(i, j)| (i - shift, j - shift))
                    .collect()
            })
            .collect();
        Network {
            n: self.n - 1,
            layers,
        }
        .compact()
    }
}

impl fmt::Display for Network {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for l in &self.layers {
            write!(f, "[")?;
            for (k, (i, j)) in l.iter().enumerate() {
                if k > 0 {
                    write!(f, ",")?;
                }
                write!(f, "({i},{j})")?;
            }
            writeln!(f, "]")?;
        }
        Ok(())
    }
}

/// Batcher's odd-even merge sort on `n` channels (any `n`, Knuth TAOCP 5.3.4 Algorithm M,
/// truncated to `n` channels). Depth `t(t+1)/2` with `t = ceil(log2 n)`.
pub fn batcher_odd_even(n: usize) -> Network {
    let mut comps = Vec::new();
    if n >= 2 {
        let t = usize::BITS - (n - 1).leading_zeros();
        let mut p = 1usize << (t - 1);
        while p > 0 {
            let mut q = 1usize << (t - 1);
            let mut r = 0usize;
            let mut d = p;
            while d > 0 {
                for i in 0..n.saturating_sub(d) {
                    if i & p == r {
                        comps.push((i as u8, (i + d) as u8));
                    }
                }
                d = q - p;
                q >>= 1;
                r = p;
            }
            p >>= 1;
        }
    }
    Network::from_comparators(n, &comps).expect("batcher network is valid")
}

/// Bitonic sort (sorting direction folded so all comparators are standard), `n` a power of two.
pub fn bitonic(n: usize) -> Network {
    assert!(n.is_power_of_two(), "bitonic network needs a power of two");
    let mut layers = Vec::new();
    let mut k = 2;
    while k <= n {
        // First merge step of block size k: compare i with its mirror inside the block.
        let mut layer = Vec::new();
        for blk in (0..n).step_by(k) {
            for i in 0..k / 2 {
                layer.push(((blk + i) as u8, (blk + k - 1 - i) as u8));
            }
        }
        layers.push(layer);
        let mut j = k / 4;
        while j > 0 {
            let mut layer = Vec::new();
            for i in 0..n {
                let p = i ^ j;
                if p > i {
                    layer.push((i as u8, p as u8));
                }
            }
            layers.push(layer);
            j /= 2;
        }
        k *= 2;
    }
    Network::from_layers(n, layers).expect("bitonic network is valid")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_roundtrip() {
        let t = "[(0,2),(1,3)]\n[(0,1),(2,3)]\n[(1,2)]\n";
        let net = Network::parse(t, None).unwrap();
        assert_eq!((net.channels(), net.depth(), net.size()), (4, 3, 5));
        assert_eq!(net.to_string(), t);
        assert!(net.is_reflection_symmetric());
    }

    #[test]
    fn rejects_reuse() {
        assert!(matches!(
            Network::parse("[(0,1),(1,2)]", None),
            Err(NetworkError::ChannelReused { .. })
        ));
    }

    #[test]
    fn batcher_depths() {
        for (n, d, s) in [
            (2, 1, 1),
            (4, 3, 5),
            (8, 6, 19),
            (16, 10, 63),
            (32, 15, 191),
        ] {
            let net = batcher_odd_even(n);
            assert_eq!((net.depth(), net.size()), (d, s), "n={n}");
        }
    }

    #[test]
    fn untangle_and_relabel() {
        let net = batcher_odd_even(8);
        let p: Vec<u8> = vec![3, 1, 7, 0, 2, 6, 4, 5];
        let g = net.relabel(&p);
        assert!(!g.is_standard());
        let u = g.untangle();
        assert!(u.is_standard());
        assert_eq!((u.depth(), u.size()), (net.depth(), net.size()));
    }

    fn sorts(net: &Network) -> bool {
        let n = net.channels();
        (0..1u64 << n).all(|v| {
            let w = net.apply_bits(v);
            w == ((1u64 << n) - 1) & !((1u64 << (n - v.count_ones() as usize)) - 1)
        })
    }

    #[test]
    fn remove_fixed_channels_keeps_sorting() {
        for base in [batcher_odd_even(10), bitonic(8)] {
            let n = base.channels();
            assert!(sorts(&base));
            for c in 0..n {
                for v in [false, true] {
                    let r = base.remove_fixed_channels(&[(c, v)]).unwrap();
                    assert_eq!(r.channels(), n - 1);
                    assert!(r.is_standard() && r.depth() <= base.depth());
                    assert!(sorts(&r), "n={n} c={c} v={v}");
                }
                for d in 0..n {
                    if d != c {
                        let r = base
                            .remove_fixed_channels(&[(c, true), (d, false)])
                            .unwrap();
                        assert!(r.channels() == n - 2 && sorts(&r), "c={c} d={d}");
                        let r = base.remove_fixed_channels(&[(c, true), (d, true)]).unwrap();
                        assert!(r.channels() == n - 2 && sorts(&r), "c={c} d={d} both +inf");
                    }
                }
            }
        }
        // a network that does not sort: the infinity can end in the wrong place
        let bad = Network::from_layers(3, vec![vec![(0, 1)]]).unwrap();
        assert!(bad.remove_fixed_channels(&[(0, true)]).is_none());
    }
}
