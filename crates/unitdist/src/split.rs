//! Symmetry-reduced case splits for k-coloring formulas of unit-distance graphs.
//!
//! A *star split* uses a vertex `c` fixed by a rotation automorphism `rho` and a
//! neighbor `u` of `c` whose orbit `u, rho(u), ..., rho^{m-1}(u)` is the *ring*. Up to a
//! permutation of colors, `c` has color 1 and the ring colors form a word in
//! `{2..k}^m`. Applying `rho` shifts the word cyclically and permuting `{2..k}`
//! relabels it, so it suffices to refute one word per orbit of `Z_m x S_{k-1}`.
//!
//! A cube may be split further on the color of one more vertex: the subcubes
//! `x(v,1), ..., x(v,k)` cover every assignment because the formula has the clause
//! "v gets some color". [`check_tree`] checks that a list of extra literal lists forms
//! such a complete split tree.

use crate::cnf::var;
use crate::graph::{Error, Graph, PointSet};

/// A verified star split.
#[derive(Clone, Debug)]
pub struct Star {
    /// Number of colors.
    pub k: u32,
    /// The fixed center.
    pub center: usize,
    /// `ring[i] = rho^i(ring[0])`.
    pub ring: Vec<usize>,
}

impl Star {
    /// Check the geometric facts the split relies on and build the ring.
    pub fn new(ps: &PointSet, g: &Graph, k: u32, step: i64, center: usize, ring_start: usize) -> Result<Star, Error> {
        if !(2..=8).contains(&k) {
            return Err(Error("star split: k must be in 2..=8".into()));
        }
        let map = ps.rotation_map(step)?.ok_or_else(|| Error(format!("rotation by xi^{step} does not map the vertex set onto itself")))?;
        if !g.is_automorphism(&map) {
            return Err(Error("rotation is not a graph automorphism".into()));
        }
        if map[center] != center {
            return Err(Error(format!("rotation does not fix vertex {center}")));
        }
        if g.adj[center].binary_search(&ring_start).is_err() {
            return Err(Error(format!("vertex {ring_start} is not a neighbor of {center}")));
        }
        let mut ring = vec![ring_start];
        loop {
            let nx = map[*ring.last().unwrap()];
            if nx == ring_start {
                break;
            }
            ring.push(nx);
            if ring.len() > g.n {
                return Err(Error("orbit does not close".into()));
            }
        }
        Ok(Star { k, center, ring })
    }

    /// Unit literals of the cube for `word` (center color 1, ring colors from the word).
    pub fn units(&self, word: &[u32]) -> Vec<i32> {
        let mut u = vec![var(self.center, 1, self.k)];
        for (&v, &c) in self.ring.iter().zip(word) {
            u.push(var(v, c, self.k));
        }
        u
    }
}

fn permutations(items: &[u32]) -> Vec<Vec<u32>> {
    if items.len() <= 1 {
        return vec![items.to_vec()];
    }
    let mut out = Vec::new();
    for i in 0..items.len() {
        let mut rest = items.to_vec();
        let x = rest.remove(i);
        for mut p in permutations(&rest) {
            p.insert(0, x);
            out.push(p);
        }
    }
    out
}

fn all_words(m: usize, k: u32) -> Vec<Vec<u32>> {
    let base = (k - 1) as usize;
    let total = base.checked_pow(m as u32).expect("too many words");
    assert!(total <= 50_000_000, "too many words to enumerate");
    (0..total)
        .map(|mut x| {
            (0..m)
                .map(|_| {
                    let d = (x % base) as u32 + 2;
                    x /= base;
                    d
                })
                .collect::<Vec<u32>>()
                .into_iter()
                .rev()
                .collect()
        })
        .collect()
}

/// Lexicographically least image of `word` under cyclic shifts and permutations of
/// the colors `2..=k`.
pub fn canonical(word: &[u32], k: u32) -> Vec<u32> {
    let colors: Vec<u32> = (2..=k).collect();
    let perms = permutations(&colors);
    let m = word.len();
    let mut best: Option<Vec<u32>> = None;
    for r in 0..m {
        for p in &perms {
            let t: Vec<u32> = (0..m).map(|i| p[(word[(i + r) % m] - 2) as usize]).collect();
            if best.as_ref().is_none_or(|b| t < *b) {
                best = Some(t);
            }
        }
    }
    best.unwrap()
}

/// One representative per orbit, sorted.
pub fn canonical_words(m: usize, k: u32) -> Vec<Vec<u32>> {
    let mut v: Vec<Vec<u32>> = all_words(m, k).iter().map(|w| canonical(w, k)).collect();
    v.sort();
    v.dedup();
    v
}

/// Check that every word in `{2..k}^m` maps into `words` under some symmetry.
/// Returns the first uncovered word.
pub fn check_cover(words: &[Vec<u32>], m: usize, k: u32) -> Result<(), Vec<u32>> {
    let set: std::collections::HashSet<&Vec<u32>> = words.iter().collect();
    for w in all_words(m, k) {
        if !set.contains(&canonical(&w, k)) {
            return Err(w);
        }
    }
    Ok(())
}

/// Check that `cubes` (lists of positive literals) form a complete split tree over
/// vertex colors: either a single empty cube, or all cubes start with `x(v, c)` for one
/// vertex `v`, every color `c` in `1..=k` occurs, and each branch is again a tree.
pub fn check_tree(cubes: &[Vec<i32>], k: u32) -> Result<(), String> {
    if cubes.len() == 1 && cubes[0].is_empty() {
        return Ok(());
    }
    if cubes.is_empty() {
        return Err("empty branch".into());
    }
    if cubes.iter().any(|c| c.is_empty()) {
        return Err("an empty cube next to other cubes".into());
    }
    let vert = |l: i32| -> Result<(usize, u32), String> {
        if l <= 0 {
            return Err(format!("split literal {l} is not positive"));
        }
        let x = (l - 1) as u32;
        Ok(((x / k) as usize, x % k + 1))
    };
    let (v0, _) = vert(cubes[0][0])?;
    for c in 1..=k {
        let branch: Vec<Vec<i32>> = cubes
            .iter()
            .filter(|cube| vert(cube[0]).map(|(v, cc)| v == v0 && cc == c).unwrap_or(false))
            .map(|cube| cube[1..].to_vec())
            .collect();
        if branch.is_empty() {
            return Err(format!("vertex {v0}: no cube for color {c}"));
        }
        check_tree(&branch, k).map_err(|e| format!("vertex {v0} color {c}: {e}"))?;
    }
    let total: usize = cubes.iter().filter(|cube| vert(cube[0]).map(|(v, _)| v == v0).unwrap_or(false)).count();
    if total != cubes.len() {
        return Err(format!("cubes split on different vertices at the same node (expected vertex {v0})"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn burnside_counts() {
        // Z7 x S3 on {2,3,4}^7: (2187 + 18 + 3 + 18) / 42 = 53
        assert_eq!(canonical_words(7, 4).len(), 53);
        // Z5 x S2 on {2,3}^5: necklaces of length 5 up to swapping colors = 4
        assert_eq!(canonical_words(5, 3).len(), 4);
        let w = canonical_words(7, 4);
        assert!(check_cover(&w, 7, 4).is_ok());
        assert!(check_cover(&w[1..], 7, 4).is_err());
    }

    #[test]
    fn split_trees() {
        let k = 4;
        let x = |v: usize, c: u32| var(v, c, k);
        assert!(check_tree(&[vec![]], k).is_ok());
        let full: Vec<Vec<i32>> = (1..=4).map(|c| vec![x(5, c)]).collect();
        assert!(check_tree(&full, k).is_ok());
        assert!(check_tree(&full[..3], k).is_err());
        // nested: color 2 of v5 split again on v9
        let mut nested: Vec<Vec<i32>> = vec![vec![x(5, 1)], vec![x(5, 3)], vec![x(5, 4)]];
        for c in 1..=4 {
            nested.push(vec![x(5, 2), x(9, c)]);
        }
        assert!(check_tree(&nested, k).is_ok());
        nested.pop();
        assert!(check_tree(&nested, k).is_err());
    }
}
