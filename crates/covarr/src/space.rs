//! Interaction space: which column sets must be covered, and how a
//! `t`-tuple of symbols maps to a dense global index.
//!
//! A set `S = (c_0 < c_1 < .. < c_{m-1})` with alphabets `v_j` owns the
//! index block `offset[S] .. offset[S] + prod v_j`; the tuple `(x_0..x_{m-1})`
//! sits at `offset[S] + sum x_j * w_j` with mixed-radix weights
//! `w_j = prod_{j' > j} v_{j'}`. Sets may have different sizes, which is how
//! mixed-strength (PICT sub-model) interactions are expressed.

use alloc::vec::Vec;

use crate::array::Sym;

/// Calls `f` for every `t`-subset of `0..k` in lexicographic order.
pub fn for_each_combination(k: usize, t: usize, mut f: impl FnMut(&[usize])) {
    if t > k {
        return;
    }
    if t == 0 {
        f(&[]);
        return;
    }
    let mut c: Vec<usize> = (0..t).collect();
    loop {
        f(&c);
        // Rightmost position that can still move right.
        let mut i = t;
        while i > 0 && c[i - 1] == i - 1 + k - t {
            i -= 1;
        }
        if i == 0 {
            return;
        }
        i -= 1;
        c[i] += 1;
        for j in i + 1..t {
            c[j] = c[j - 1] + 1;
        }
    }
}

/// Binomial coefficient with saturation.
pub fn binomial(n: usize, k: usize) -> usize {
    if k > n {
        return 0;
    }
    let k = k.min(n - k);
    let mut r: u128 = 1;
    for i in 0..k {
        r = r * (n - i) as u128 / (i + 1) as u128;
        if r > usize::MAX as u128 {
            return usize::MAX;
        }
    }
    r as usize
}

/// One column's membership in a set: the set id and the column's weight in it.
#[derive(Clone, Copy, Debug)]
pub struct Incidence {
    pub set: u32,
    pub weight: u32,
}

/// The interaction space (CSR list of column sets + index layout).
#[derive(Clone, Debug)]
pub struct Space {
    levels: Vec<u16>,
    set_start: Vec<u32>,
    set_cols: Vec<u32>,
    set_weights: Vec<u32>,
    offset: Vec<u32>,
    total: u32,
    incidence: Vec<Vec<Incidence>>,
}

/// Error raised when an interaction space would not fit the 32-bit index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TooLarge;

impl Space {
    /// All `t`-subsets of the `k = levels.len()` columns.
    pub fn uniform(levels: &[u16], t: usize) -> Result<Space, TooLarge> {
        let mut sets: Vec<Vec<usize>> = Vec::new();
        let k = levels.len();
        let t = t.min(k);
        if binomial(k, t) > 50_000_000 {
            return Err(TooLarge);
        }
        for_each_combination(k, t, |s| sets.push(s.to_vec()));
        Space::from_sets(levels, &sets)
    }

    /// An explicit list of column sets (each is sorted and deduplicated here;
    /// duplicate sets are dropped).
    pub fn from_sets(levels: &[u16], sets: &[Vec<usize>]) -> Result<Space, TooLarge> {
        let mut norm: Vec<Vec<usize>> = sets
            .iter()
            .map(|s| {
                let mut s = s.clone();
                s.sort_unstable();
                s.dedup();
                s
            })
            .filter(|s| !s.is_empty())
            .collect();
        norm.sort();
        norm.dedup();
        // Drop sets contained in a larger set: covering the superset covers them.
        if norm.iter().any(|s| s.len() != norm[0].len()) {
            let all = norm.clone();
            norm.retain(|s| !all.iter().any(|o| o.len() > s.len() && s.iter().all(|c| o.contains(c))));
        }
        let mut sp = Space {
            levels: levels.to_vec(),
            set_start: Vec::with_capacity(norm.len() + 1),
            set_cols: Vec::new(),
            set_weights: Vec::new(),
            offset: Vec::with_capacity(norm.len() + 1),
            total: 0,
            incidence: alloc::vec![Vec::new(); levels.len()],
        };
        let mut total: u64 = 0;
        sp.set_start.push(0);
        for (sid, s) in norm.iter().enumerate() {
            let mut w: u64 = 1;
            let mut ws = alloc::vec![0u32; s.len()];
            for j in (0..s.len()).rev() {
                ws[j] = w as u32;
                w *= levels[s[j]] as u64;
                if w > u32::MAX as u64 {
                    return Err(TooLarge);
                }
            }
            sp.offset.push(total as u32);
            total += w;
            if total > (u32::MAX as u64) / 2 {
                return Err(TooLarge);
            }
            for (j, &c) in s.iter().enumerate() {
                sp.set_cols.push(c as u32);
                sp.set_weights.push(ws[j]);
                sp.incidence[c].push(Incidence { set: sid as u32, weight: ws[j] });
            }
            sp.set_start.push(sp.set_cols.len() as u32);
        }
        sp.offset.push(total as u32);
        sp.total = total as u32;
        Ok(sp)
    }

    /// Column alphabets.
    #[inline]
    pub fn levels(&self) -> &[u16] {
        &self.levels
    }
    /// Number of columns.
    #[inline]
    pub fn cols(&self) -> usize {
        self.levels.len()
    }
    /// Number of column sets.
    #[inline]
    pub fn num_sets(&self) -> usize {
        self.offset.len() - 1
    }
    /// Total number of tuples over all sets.
    #[inline]
    pub fn total(&self) -> usize {
        self.total as usize
    }
    /// Columns of set `s`.
    #[inline]
    pub fn set_cols(&self, s: usize) -> &[u32] {
        &self.set_cols[self.set_start[s] as usize..self.set_start[s + 1] as usize]
    }
    /// Mixed-radix weights of set `s`.
    #[inline]
    pub fn set_weights(&self, s: usize) -> &[u32] {
        &self.set_weights[self.set_start[s] as usize..self.set_start[s + 1] as usize]
    }
    /// First global index of set `s`.
    #[inline]
    pub fn offset(&self, s: usize) -> u32 {
        self.offset[s]
    }
    /// Number of tuples of set `s`.
    #[inline]
    pub fn set_size(&self, s: usize) -> u32 {
        self.offset[s + 1] - self.offset[s]
    }
    /// Sets containing column `c`, with the column's weight in each.
    #[inline]
    pub fn incidence(&self, c: usize) -> &[Incidence] {
        &self.incidence[c]
    }
    /// Largest set size (the strength `t` for uniform spaces).
    pub fn max_strength(&self) -> usize {
        (0..self.num_sets()).map(|s| self.set_cols(s).len()).max().unwrap_or(0)
    }

    /// Global index of the tuple that `row` shows on set `s`.
    #[inline]
    pub fn index_of(&self, s: usize, row: &[Sym]) -> u32 {
        let a = self.set_start[s] as usize;
        let b = self.set_start[s + 1] as usize;
        let mut x = self.offset[s];
        for i in a..b {
            x += row[self.set_cols[i] as usize] as u32 * self.set_weights[i];
        }
        x
    }

    /// The set that owns global tuple index `g`.
    #[inline]
    pub fn set_of(&self, g: u32) -> usize {
        // offset is sorted ascending; find last s with offset[s] <= g.
        match self.offset.binary_search(&g) {
            Ok(mut s) => {
                // Sets never have size 0, so offsets are strictly increasing.
                if s == self.num_sets() {
                    s -= 1;
                }
                s
            }
            Err(s) => s - 1,
        }
    }

    /// Decodes tuple `g` into `(set, symbols)`, writing symbols in set-column order.
    #[inline]
    pub fn decode(&self, g: u32, out: &mut Vec<Sym>) -> usize {
        let s = self.set_of(g);
        let mut x = g - self.offset[s];
        out.clear();
        let cols = self.set_cols(s);
        for &c in cols.iter().rev() {
            let v = self.levels[c as usize] as u32;
            out.push((x % v) as Sym);
            x /= v;
        }
        out.reverse();
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    #[test]
    fn combinations() {
        let mut n = 0;
        let mut last = Vec::new();
        for_each_combination(6, 3, |c| {
            n += 1;
            assert!(c.windows(2).all(|w| w[0] < w[1]));
            last = c.to_vec();
        });
        assert_eq!(n, 20);
        assert_eq!(last, vec![3, 4, 5]);
        assert_eq!(binomial(100, 3), 161_700);
        let mut m = 0;
        for_each_combination(4, 4, |_| m += 1);
        assert_eq!(m, 1);
        let mut z = 0;
        for_each_combination(3, 0, |_| z += 1);
        assert_eq!(z, 1);
    }
    #[test]
    fn index_decode_round_trip() {
        let levels = vec![2, 3, 4, 5];
        let sp = Space::uniform(&levels, 2).unwrap();
        assert_eq!(sp.num_sets(), 6);
        assert_eq!(sp.total(), 6 + 8 + 10 + 12 + 15 + 20);
        let mut buf = Vec::new();
        for g in 0..sp.total() as u32 {
            let s = sp.decode(g, &mut buf);
            let mut row = vec![0u16; 4];
            for (j, &c) in sp.set_cols(s).iter().enumerate() {
                row[c as usize] = buf[j];
            }
            assert_eq!(sp.index_of(s, &row), g);
        }
    }
    #[test]
    fn mixed_strength_drops_subsets() {
        let sp = Space::from_sets(&[2, 2, 2, 2], &[vec![0, 1], vec![1, 2], vec![0, 1, 2], vec![2, 3]]).unwrap();
        assert_eq!(sp.num_sets(), 2); // {0,1,2} and {2,3}
        assert_eq!(sp.total(), 8 + 4);
    }
}
