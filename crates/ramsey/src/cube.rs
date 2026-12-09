//! Cube-and-conquer certificates.
//!
//! A certificate for a formula `F` is a text DRAT stream cut into sections by header
//! lines `c cube L1 L2 ... 0`. The section after a header is a DRAT refutation of
//! `F ∧ L1 ∧ L2 ∧ ...` (the cube literals are added as unit clauses). The checker
//!
//! 1. checks every section with a fresh [`Checker`] on `F` plus that section's units, and
//! 2. checks that the cubes are the leaves of one complete binary decision tree: every
//!    inner node branches on one variable, both branches present. Every total assignment
//!    then satisfies some cube, so `F` is unsatisfiable.
//!
//! A cube refuted by unit propagation alone needs only the section `0`.
//!
//! Deletions of clauses that are reasons of top-level assignments are ignored (the
//! cube units make many clauses satisfied at the top level, and solvers delete them;
//! recomputing the top level after each would dominate the check). Ignoring a
//! deletion is sound: the checker then works on a superset of the specified clauses.

use crate::cnf::Cnf;
use crate::drat::{CheckError, Checker, Step};
use std::io::{BufRead, Read};

/// Totals over all sections of a verified certificate.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CubeReport {
    pub cubes: u64,
    pub max_depth: usize,
    pub lemmas: u64,
    pub rat_lemmas: u64,
    pub deletions: u64,
    pub missing_deletions: u64,
    /// Deletions of top-level reasons, ignored (see [`Checker::keep_reasons`]).
    pub reason_deletions: u64,
}

/// Check that `cubes` are exactly the leaves of a complete binary decision tree.
pub fn check_cover(cubes: &[Vec<i32>]) -> Result<(), String> {
    if cubes.is_empty() {
        return Err("no cubes".into());
    }
    let idx: Vec<usize> = (0..cubes.len()).collect();
    cover(cubes, &idx, 0)
}

fn cover(cubes: &[Vec<i32>], idx: &[usize], depth: usize) -> Result<(), String> {
    // All cubes in `idx` share their first `depth` literals.
    if idx.len() == 1 && cubes[idx[0]].len() == depth {
        return Ok(());
    }
    let mut v = 0i32;
    for &i in idx {
        let c = &cubes[i];
        if c.len() <= depth {
            return Err(format!("cube {} ends inside the tree (it is a prefix of another cube)", i + 1));
        }
        if v == 0 {
            v = c[depth].abs();
        } else if c[depth].abs() != v {
            return Err(format!("cubes branch on variables {v} and {} at the same node", c[depth].abs()));
        }
    }
    let pos: Vec<usize> = idx.iter().copied().filter(|&i| cubes[i][depth] > 0).collect();
    let neg: Vec<usize> = idx.iter().copied().filter(|&i| cubes[i][depth] < 0).collect();
    if pos.is_empty() || neg.is_empty() {
        let prefix: Vec<String> = cubes[idx[0]][..depth].iter().map(|l| l.to_string()).collect();
        let missing = if pos.is_empty() { v } else { -v };
        return Err(format!("branch [{}] {missing} has no cube", prefix.join(" ")));
    }
    cover(cubes, &pos, depth + 1)?;
    cover(cubes, &neg, depth + 1)
}

fn parse_lits(toks: &[&str], what: &str) -> Result<Vec<i32>, CheckError> {
    let mut out = Vec::new();
    for (j, t) in toks.iter().enumerate() {
        let l: i32 = t.parse().map_err(|_| CheckError::Parse(format!("{what}: bad token {t:?}")))?;
        if l == 0 {
            if j + 1 != toks.len() {
                return Err(CheckError::Parse(format!("{what}: text after 0")));
            }
            return Ok(out);
        }
        out.push(l);
    }
    Err(CheckError::Parse(format!("{what}: missing 0")))
}

/// Check a cube-and-conquer certificate (text DRAT with `c cube` headers) for `cnf`.
pub fn check_cubes<R: Read>(cnf: &Cnf, r: R) -> Result<CubeReport, String> {
    let br = std::io::BufReader::with_capacity(1 << 20, r);
    let mut rep = CubeReport::default();
    let mut cubes: Vec<Vec<i32>> = Vec::new();
    let mut cur: Option<Checker> = None;
    let mut pending: Vec<i32> = Vec::new();
    let mut del = false;
    let finish = |c: Checker, cube: &[i32], rep: &mut CubeReport| -> Result<(), String> {
        match c.finish() {
            Ok(r) => {
                rep.lemmas += r.lemmas;
                rep.rat_lemmas += r.rat_lemmas;
                rep.deletions += r.deletions;
                rep.missing_deletions += r.missing_deletions;
                rep.reason_deletions += r.reason_deletions;
                Ok(())
            }
            Err(e) => {
                let c: Vec<String> = cube.iter().map(|l| l.to_string()).collect();
                Err(format!("cube {} [{}]: {e}", rep.cubes, c.join(" ")))
            }
        }
    };
    for (lineno, line) in br.lines().enumerate() {
        let line = line.map_err(|e| e.to_string())?;
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("c cube") {
            if !pending.is_empty() || del {
                return Err(format!("line {}: header inside a clause", lineno + 1));
            }
            if let Some(c) = cur.take() {
                finish(c, cubes.last().unwrap(), &mut rep)?;
            }
            let toks: Vec<&str> = rest.split_whitespace().collect();
            let cube = parse_lits(&toks, &format!("line {}", lineno + 1)).map_err(|e| e.to_string())?;
            if let Some(l) = cube.iter().find(|l| l.unsigned_abs() as usize > cnf.nvars as usize) {
                return Err(format!("line {}: cube literal {l} is not a formula variable", lineno + 1));
            }
            let units: Vec<Vec<i32>> = cube.iter().map(|&l| vec![l]).collect();
            cur = Some(Checker::with_extra(cnf, &units).keep_reasons(true));
            rep.cubes += 1;
            rep.max_depth = rep.max_depth.max(cube.len());
            cubes.push(cube);
            continue;
        }
        if t.is_empty() || t.starts_with('c') {
            continue;
        }
        let Some(chk) = cur.as_mut() else {
            return Err(format!("line {}: proof step before the first `c cube` header", lineno + 1));
        };
        for tok in t.split_whitespace() {
            if tok == "d" {
                if !pending.is_empty() {
                    return Err(format!("line {}: 'd' inside a clause", lineno + 1));
                }
                del = true;
                continue;
            }
            let l: i32 = tok.parse().map_err(|_| format!("line {}: bad token {tok:?}", lineno + 1))?;
            if l == 0 {
                let c = std::mem::take(&mut pending);
                chk.step(&if del { Step::Delete(c) } else { Step::Add(c) });
                del = false;
            } else {
                pending.push(l);
            }
        }
    }
    if !pending.is_empty() || del {
        return Err("unterminated last step".into());
    }
    match cur.take() {
        Some(c) => finish(c, cubes.last().unwrap(), &mut rep)?,
        None => return Err("no `c cube` header".into()),
    }
    check_cover(&cubes)?;
    Ok(rep)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cubes(s: &[&[i32]]) -> Vec<Vec<i32>> {
        s.iter().map(|c| c.to_vec()).collect()
    }

    #[test]
    fn cover_accepts_complete_trees() {
        assert!(check_cover(&cubes(&[&[]])).is_ok());
        assert!(check_cover(&cubes(&[&[1], &[-1]])).is_ok());
        assert!(check_cover(&cubes(&[&[1, 2], &[1, -2], &[-1, 3, 4], &[-1, 3, -4], &[-1, -3]])).is_ok());
        // Order of the leaves does not matter.
        assert!(check_cover(&cubes(&[&[-1, -3], &[1, -2], &[-1, 3, -4], &[1, 2], &[-1, 3, 4]])).is_ok());
    }

    #[test]
    fn cover_rejects_gaps_and_overlaps() {
        assert!(check_cover(&cubes(&[])).is_err());
        assert!(check_cover(&cubes(&[&[1]])).is_err()); // -1 missing
        assert!(check_cover(&cubes(&[&[1, 2], &[1, -2], &[-1, 3]])).is_err()); // -1 -3 missing
        assert!(check_cover(&cubes(&[&[1, 2], &[1, -3], &[-1]])).is_err()); // different variables
        assert!(check_cover(&cubes(&[&[1], &[1, 2], &[-1]])).is_err()); // prefix
        assert!(check_cover(&cubes(&[&[1], &[1], &[-1]])).is_err()); // duplicate
    }

    /// Brute force: the cubes of an accepted tree cover all assignments of their variables.
    #[test]
    fn accepted_trees_cover_everything() {
        let mut seed = 0x9e3779b97f4a7c15u64;
        let mut rnd = |m: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % m
        };
        for _ in 0..300 {
            // Random tree over variables 1..=4.
            let mut leaves = vec![vec![]];
            for _ in 0..rnd(6) {
                let i = rnd(leaves.len() as u64) as usize;
                let c: Vec<i32> = leaves.swap_remove(i);
                let v = 1 + rnd(4) as i32;
                let mut a = c.clone();
                a.push(v);
                let mut b = c;
                b.push(-v);
                leaves.push(a);
                leaves.push(b);
            }
            // Randomly drop a leaf: then it must be rejected iff the remaining cubes miss an assignment.
            let drop = rnd(3) == 0 && leaves.len() > 1;
            if drop {
                let i = rnd(leaves.len() as u64) as usize;
                leaves.swap_remove(i);
            }
            let covers = (0..16u32).all(|m| {
                leaves.iter().any(|c| c.iter().all(|&l| ((m >> (l.abs() - 1)) & 1 == 1) == (l > 0)))
            });
            if check_cover(&leaves).is_ok() {
                assert!(covers, "accepted a tree that misses an assignment: {leaves:?}");
            }
            if !drop {
                assert!(check_cover(&leaves).is_ok(), "rejected a complete tree: {leaves:?}");
            }
        }
    }

    #[test]
    fn stream_checks_each_cube_and_the_cover() {
        // F = (x1 | x2) & (x1 | -x2) & (-x1 | x2) & (-x1 | -x2): unsatisfiable.
        let f = Cnf { nvars: 2, clauses: vec![vec![1, 2], vec![1, -2], vec![-1, 2], vec![-1, -2]] };
        let ok = "c cube 1 0\n0\nc cube -1 0\n0\n";
        let r = check_cubes(&f, ok.as_bytes()).unwrap();
        assert_eq!((r.cubes, r.max_depth), (2, 1));
        // Missing branch.
        assert!(check_cubes(&f, "c cube 1 0\n0\n".as_bytes()).unwrap_err().contains("has no cube"));
        // A section that does not refute its cube.
        let g = Cnf { nvars: 2, clauses: vec![vec![1, 2]] };
        assert!(check_cubes(&g, ok.as_bytes()).is_err());
        // Steps before any header.
        assert!(check_cubes(&f, "0\nc cube 0\n0\n".as_bytes()).is_err());
        // Literal outside the formula.
        assert!(check_cubes(&f, "c cube 3 0\n0\nc cube -3 0\n0\n".as_bytes()).is_err());
        // Root cube with a real refutation.
        let r = check_cubes(&f, "c cube 0\n1 0\n0\n".as_bytes()).unwrap();
        assert_eq!((r.cubes, r.lemmas), (1, 2));
    }
}
