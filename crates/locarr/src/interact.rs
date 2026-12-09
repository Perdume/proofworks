//! Interactions: `t` columns with one symbol each, numbered densely.
//!
//! The column tuples `c_1 < ... < c_t` are listed in lexicographic order; the
//! interactions of tuple `j` get the ids `off[j] .. off[j+1]`, in mixed radix
//! with the last column fastest.

use alloc::vec::Vec;

/// One interaction: `(column, symbol)` pairs with increasing columns.
pub type Interaction = Vec<(usize, u8)>;

/// The `t`-way column tuples of a level list and their interaction ids.
#[derive(Clone, Debug)]
pub struct Tuples {
    /// Strength.
    pub t: usize,
    /// Number of symbols of each column.
    pub levels: Vec<u8>,
    cols: Vec<u32>,
    strides: Vec<u32>,
    off: Vec<usize>,
}

/// `C(n, r)`, saturating.
pub fn binom(n: usize, r: usize) -> u128 {
    if r > n {
        return 0;
    }
    let r = r.min(n - r);
    let mut x: u128 = 1;
    for i in 0..r {
        x = x.saturating_mul((n - i) as u128) / (i as u128 + 1);
    }
    x
}

impl Tuples {
    /// All `t`-subsets of the columns. Panics unless `1 <= t <= k`.
    pub fn new(levels: &[u8], t: usize) -> Tuples {
        let k = levels.len();
        assert!(t >= 1 && t <= k, "strength must be between 1 and the number of columns");
        let mut cols = Vec::new();
        let mut strides = Vec::new();
        let mut off = alloc::vec![0usize];
        let mut c: Vec<usize> = (0..t).collect();
        loop {
            let mut s = 1u32;
            let mut st = alloc::vec![0u32; t];
            for i in (0..t).rev() {
                st[i] = s;
                s *= levels[c[i]] as u32;
            }
            cols.extend(c.iter().map(|&x| x as u32));
            strides.extend_from_slice(&st);
            off.push(off.last().unwrap() + s as usize);
            // next combination
            let mut i = t;
            loop {
                if i == 0 {
                    return Tuples { t, levels: levels.to_vec(), cols, strides, off };
                }
                i -= 1;
                if c[i] < k - t + i {
                    c[i] += 1;
                    for j in i + 1..t {
                        c[j] = c[j - 1] + 1;
                    }
                    break;
                }
            }
        }
    }

    /// Number of column tuples.
    pub fn count(&self) -> usize {
        self.off.len() - 1
    }

    /// Number of interactions.
    pub fn interactions(&self) -> usize {
        *self.off.last().unwrap()
    }

    /// Columns of tuple `j`.
    #[inline]
    pub fn cols(&self, j: usize) -> &[u32] {
        &self.cols[j * self.t..(j + 1) * self.t]
    }

    /// Mixed-radix strides of tuple `j`'s columns.
    #[inline]
    pub fn strides(&self, j: usize) -> &[u32] {
        &self.strides[j * self.t..(j + 1) * self.t]
    }

    /// First interaction id of tuple `j`.
    #[inline]
    pub fn offset(&self, j: usize) -> usize {
        self.off[j]
    }

    /// Id of the interaction of tuple `j` that the row covers.
    #[inline]
    pub fn id(&self, j: usize, row: &[u8]) -> usize {
        let mut x = self.off[j];
        let base = j * self.t;
        for i in 0..self.t {
            x += row[self.cols[base + i] as usize] as usize * self.strides[base + i] as usize;
        }
        x
    }

    /// Tuple of interaction `id`.
    pub fn tuple_of(&self, id: usize) -> usize {
        // largest j with off[j] <= id
        self.off.partition_point(|&o| o <= id) - 1
    }

    /// The interaction with this id.
    pub fn decode(&self, id: usize) -> Interaction {
        let j = self.tuple_of(id);
        let mut rest = (id - self.off[j]) as u32;
        let mut out = Vec::with_capacity(self.t);
        for i in 0..self.t {
            let s = self.strides(j)[i];
            out.push((self.cols(j)[i] as usize, (rest / s) as u8));
            rest %= s;
        }
        out
    }

    /// The interaction with this id into `out[..t]` (no allocation).
    #[inline]
    pub fn decode_into(&self, id: usize, out: &mut [(usize, u8)]) {
        let j = self.tuple_of(id);
        let mut rest = (id - self.off[j]) as u32;
        for i in 0..self.t {
            let s = self.strides[j * self.t + i];
            out[i] = (self.cols[j * self.t + i] as usize, (rest / s) as u8);
            rest %= s;
        }
    }

    /// For each column, the tuples containing it with that column's stride.
    pub fn by_column(&self) -> Vec<Vec<(u32, u32)>> {
        let mut out = alloc::vec![Vec::new(); self.levels.len()];
        for j in 0..self.count() {
            for i in 0..self.t {
                out[self.cols(j)[i] as usize].push((j as u32, self.strides(j)[i]));
            }
        }
        out
    }
}

/// `{(c1,s1),(c2,s2)}` rendered as `c1=s1 c2=s2` (1-based columns).
pub fn show(i: &Interaction) -> alloc::string::String {
    let parts: Vec<alloc::string::String> = i.iter().map(|&(c, s)| alloc::format!("f{}={}", c + 1, s)).collect();
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_dense_and_decode() {
        let lv = [2u8, 3, 2, 4];
        for t in 1..=4 {
            let tu = Tuples::new(&lv, t);
            assert_eq!(tu.count() as u128, binom(4, t));
            let mut seen = alloc::vec![false; tu.interactions()];
            for j in 0..tu.count() {
                let cols = tu.cols(j).to_vec();
                // enumerate all value combos via rows
                let n: usize = cols.iter().map(|&c| lv[c as usize] as usize).product();
                for x in 0..n {
                    let mut row = [0u8; 4];
                    let mut y = x;
                    for &c in cols.iter().rev() {
                        row[c as usize] = (y % lv[c as usize] as usize) as u8;
                        y /= lv[c as usize] as usize;
                    }
                    let id = tu.id(j, &row);
                    assert!(!seen[id]);
                    seen[id] = true;
                    let dec = tu.decode(id);
                    assert_eq!(dec.len(), t);
                    for &(c, s) in &dec {
                        assert_eq!(row[c], s);
                    }
                    assert_eq!(tu.tuple_of(id), j);
                }
            }
            assert!(seen.iter().all(|&b| b));
        }
    }
}
