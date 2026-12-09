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

/// Check one section (the proof of one cube) with a fresh checker.
fn check_section(cnf: &Cnf, cube: &[i32], body: &[u8]) -> Result<crate::drat::Report, String> {
    let units: Vec<Vec<i32>> = cube.iter().map(|&l| vec![l]).collect();
    let mut chk = Checker::with_extra(cnf, &units).keep_reasons(true);
    let mut pending: Vec<i32> = Vec::new();
    let mut del = false;
    for line in body.split(|&b| b == b'\n') {
        let t = std::str::from_utf8(line).map_err(|_| "proof is not text".to_string())?.trim();
        if t.is_empty() || t.starts_with('c') {
            continue;
        }
        for tok in t.split_whitespace() {
            if tok == "d" {
                if !pending.is_empty() {
                    return Err("'d' inside a clause".into());
                }
                del = true;
                continue;
            }
            let l: i32 = tok.parse().map_err(|_| format!("bad token {tok:?}"))?;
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
    chk.finish().map_err(|e| e.to_string())
}

/// Check a cube-and-conquer certificate (text DRAT with `c cube` headers) for `cnf`,
/// sections in parallel on `threads` threads.
pub fn check_cubes<R: Read>(cnf: &Cnf, r: R, threads: usize) -> Result<CubeReport, String> {
    use std::sync::mpsc::sync_channel;
    use std::sync::{Arc, Mutex};
    let threads = threads.max(1);
    let mut br = std::io::BufReader::with_capacity(1 << 20, r);
    let mut cubes: Vec<Vec<i32>> = Vec::new();
    let results: Mutex<Vec<(usize, Result<crate::drat::Report, String>)>> = Mutex::new(Vec::new());
    let (tx, rx) = sync_channel::<(usize, Vec<u8>)>(threads);
    let rx = Arc::new(Mutex::new(rx));
    let cube_list: Mutex<Vec<Vec<i32>>> = Mutex::new(Vec::new());
    let read_err = std::thread::scope(|sc| -> Result<(), String> {
        for _ in 0..threads {
            let rx = Arc::clone(&rx);
            let results = &results;
            let cube_list = &cube_list;
            sc.spawn(move || {
                loop {
                    let msg = rx.lock().unwrap().recv();
                    let Ok((i, body)) = msg else { break };
                    let cube = cube_list.lock().unwrap()[i].clone();
                    let r = check_section(cnf, &cube, &body);
                    results.lock().unwrap().push((i, r));
                }
            });
        }
        let mut body: Vec<u8> = Vec::new();
        let mut line: Vec<u8> = Vec::new();
        let mut lineno = 0u64;
        let send = |i: usize, b: Vec<u8>| tx.send((i, b)).map_err(|e| e.to_string());
        loop {
            line.clear();
            let n = br.read_until(b'\n', &mut line).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            lineno += 1;
            let t = std::str::from_utf8(&line).map_err(|_| format!("line {lineno}: not text"))?.trim();
            if let Some(rest) = t.strip_prefix("c cube") {
                let toks: Vec<&str> = rest.split_whitespace().collect();
                let cube = parse_lits(&toks, &format!("line {lineno}")).map_err(|e| e.to_string())?;
                if let Some(l) = cube.iter().find(|l| l.unsigned_abs() as usize > cnf.nvars as usize) {
                    return Err(format!("line {lineno}: cube literal {l} is not a formula variable"));
                }
                if !cubes.is_empty() {
                    send(cubes.len() - 1, std::mem::take(&mut body))?;
                }
                cube_list.lock().unwrap().push(cube.clone());
                cubes.push(cube);
                continue;
            }
            if cubes.is_empty() {
                if t.is_empty() || t.starts_with('c') {
                    continue;
                }
                return Err(format!("line {lineno}: proof step before the first `c cube` header"));
            }
            body.extend_from_slice(&line);
        }
        if cubes.is_empty() {
            return Err("no `c cube` header".into());
        }
        send(cubes.len() - 1, body)?;
        drop(tx);
        Ok(())
    });
    read_err?;
    let mut res = results.into_inner().unwrap();
    res.sort_by_key(|(i, _)| *i);
    let mut rep = CubeReport { cubes: cubes.len() as u64, ..CubeReport::default() };
    rep.max_depth = cubes.iter().map(|c| c.len()).max().unwrap_or(0);
    for (i, r) in res {
        match r {
            Ok(r) => {
                rep.lemmas += r.lemmas;
                rep.rat_lemmas += r.rat_lemmas;
                rep.deletions += r.deletions;
                rep.missing_deletions += r.missing_deletions;
                rep.reason_deletions += r.reason_deletions;
            }
            Err(e) => {
                let c: Vec<String> = cubes[i].iter().map(|l| l.to_string()).collect();
                return Err(format!("cube {} [{}]: {e}", i + 1, c.join(" ")));
            }
        }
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
            let covers = (0..16u32)
                .all(|m| leaves.iter().any(|c| c.iter().all(|&l| ((m >> (l.abs() - 1)) & 1 == 1) == (l > 0))));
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
        let r = check_cubes(&f, ok.as_bytes(), 2).unwrap();
        assert_eq!((r.cubes, r.max_depth), (2, 1));
        // Missing branch.
        assert!(check_cubes(&f, "c cube 1 0\n0\n".as_bytes(), 1).unwrap_err().contains("has no cube"));
        // A section that does not refute its cube.
        let g = Cnf { nvars: 2, clauses: vec![vec![1, 2]] };
        assert!(check_cubes(&g, ok.as_bytes(), 3).is_err());
        // Steps before any header.
        assert!(check_cubes(&f, "0\nc cube 0\n0\n".as_bytes(), 1).is_err());
        // Literal outside the formula.
        assert!(check_cubes(&f, "c cube 3 0\n0\nc cube -3 0\n0\n".as_bytes(), 1).is_err());
        // Root cube with a real refutation.
        let r = check_cubes(&f, "c cube 0\n1 0\n0\n".as_bytes(), 1).unwrap();
        assert_eq!((r.cubes, r.lemmas), (1, 2));
    }
}
