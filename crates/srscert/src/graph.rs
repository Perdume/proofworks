//! Residue-graph proofs, no SAT and no certificate file: the checker decides the claim itself
//! with exact integer arithmetic.
//!
//! Claim: every nonconvergent trajectory of a Collatz-type map `G` has infinitely many
//! elements `n` with `n mod 2^k` in a set `A`.
//!
//! The graph has a vertex for every residue mod `2^k` (in the map's domain) outside `A`, and
//! an edge `r -> r'` whenever some `n ≡ r` has `G(n) ≡ r'` (all such `r'` are found by
//! running `n` over `r + 2^k x`, `0 <= x < s`, where `s` is the branch's divisor). A trajectory
//! that avoids `A` from some time on walks this graph forever, so it ends inside one strongly
//! connected component (SCC). Each SCC with an internal edge must be one of:
//!
//! * **isolated**: every vertex has exactly one internal successor, so the SCC is one simple
//!   cycle. Following it forever pins the value to the fixed point `x* = β/(γ-α)` of the
//!   composed affine map `x -> (α x + β)/γ`; if that is not a positive integer, or is one whose
//!   trajectory reaches 1, no nonconvergent trajectory ends here.
//! * **contracting**: an integer potential `ψ` exists with `ψ(v) >= ψ(u) + S·w(u,v) + 1` on every
//!   internal edge, where `w = P·[p = 3] - Q·log2(s)` and `P/Q` is an upper convergent of
//!   `log2 3` (checked: `3^Q < 2^P`). Then `V = S·Q·log2 n + ψ` drops by at least 1/2 at every
//!   step with `n >= N1`, so a trajectory staying in the SCC must reach some `n < N1`; every such
//!   `n` is checked to reach 1.
//!
//! This is the argument of Yolcu–Aaronson–Heule's Proposition 4.7, made exact and mechanical.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

/// Map branch: on `n ≡ res (mod modulus)`, `G(n) = (p n + q) / s`.
#[derive(Clone, Copy, Debug)]
pub struct Br {
    pub modulus: u64,
    pub res: u64,
    pub p: i128,
    pub q: i128,
    pub s: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapName {
    /// n/2, 3n+1
    C,
    /// n/2, (3n+1)/2
    T,
    /// Yolcu et al.'s S on odd numbers: (3n+1)/2 on 3 mod 4, (3n+1)/4 on 1 mod 8, (n-1)/4 on 5 mod 8
    S,
}

impl MapName {
    pub fn parse(s: &str) -> Option<MapName> {
        match s {
            "C" => Some(MapName::C),
            "T" => Some(MapName::T),
            "S" => Some(MapName::S),
            _ => None,
        }
    }
    fn branches(self) -> Vec<Br> {
        match self {
            MapName::C => vec![
                Br {
                    modulus: 2,
                    res: 0,
                    p: 1,
                    q: 0,
                    s: 2,
                },
                Br {
                    modulus: 2,
                    res: 1,
                    p: 3,
                    q: 1,
                    s: 1,
                },
            ],
            MapName::T => vec![
                Br {
                    modulus: 2,
                    res: 0,
                    p: 1,
                    q: 0,
                    s: 2,
                },
                Br {
                    modulus: 2,
                    res: 1,
                    p: 3,
                    q: 1,
                    s: 2,
                },
            ],
            MapName::S => vec![
                Br {
                    modulus: 4,
                    res: 3,
                    p: 3,
                    q: 1,
                    s: 2,
                },
                Br {
                    modulus: 8,
                    res: 1,
                    p: 3,
                    q: 1,
                    s: 4,
                },
                Br {
                    modulus: 8,
                    res: 5,
                    p: 1,
                    q: -1,
                    s: 4,
                },
            ],
        }
    }
    fn odd_only(self) -> bool {
        self == MapName::S
    }
    fn apply(self, n: u128) -> Option<u128> {
        let n_i = n as i128;
        for b in self.branches() {
            if n % b.modulus as u128 == b.res as u128 {
                let num = b.p.checked_mul(n_i)?.checked_add(b.q)?;
                if num % b.s as i128 != 0 {
                    return None;
                }
                return Some((num / b.s as i128) as u128);
            }
        }
        None
    }
    fn name(self) -> &'static str {
        match self {
            MapName::C => "C (n/2, 3n+1)",
            MapName::T => "T (n/2, (3n+1)/2)",
            MapName::S => "S ((3n+1)/2 on 3 mod 4, (3n+1)/4 on 1 mod 8, (n-1)/4 on 5 mod 8)",
        }
    }
}

/// Upper convergents P/Q of log2 3 tried in order.
const UPPER: [(u64, u64); 4] = [
    (485, 306),
    (24727, 15601),
    (125743, 79335),
    (301994, 190537),
];

/// 3^q < 2^p, exactly (little-endian u32 limbs).
pub fn three_pow_below_two_pow(q: u64, p: u64) -> bool {
    let mut limbs: Vec<u32> = vec![1];
    let mut left = q;
    while left > 0 {
        let e = left.min(20);
        left -= e;
        let mul = 3u64.pow(e as u32);
        let mut carry = 0u64;
        for l in limbs.iter_mut() {
            let v = (*l as u64) * mul + carry;
            *l = v as u32;
            carry = v >> 32;
        }
        while carry > 0 {
            limbs.push(carry as u32);
            carry >>= 32;
        }
    }
    let top = *limbs.last().unwrap();
    let bits = (limbs.len() as u64 - 1) * 32 + (32 - top.leading_zeros() as u64);
    // 3^q has `bits` bits, so 2^(bits-1) <= 3^q < 2^bits; 3^q is odd, never a power of two
    bits <= p
}

#[derive(Clone, Debug)]
pub struct SccReport {
    pub vertices: Vec<u64>,
    /// "isolated-expanding", "isolated-contracting" or "contracting"
    pub kind: &'static str,
    pub n1: u128,
}

#[derive(Clone, Debug)]
pub struct GraphProof {
    pub statement: String,
    pub sccs: Vec<SccReport>,
    /// every n < bound was checked to reach 1
    pub bound: u128,
}

struct G {
    verts: Vec<u64>,
    idx: Vec<Option<usize>>,
    /// (target vertex index, branch index)
    out: Vec<Vec<(usize, usize)>>,
}

fn build(map: MapName, k: u32, avoid: &[u64]) -> Result<(G, Vec<Br>), String> {
    let m = 1u64 << k;
    let brs = map.branches();
    for b in &brs {
        if m % b.modulus != 0 {
            return Err(format!(
                "this map needs k >= {}",
                63 - b.modulus.leading_zeros()
            ));
        }
    }
    let in_dom = |r: u64| !map.odd_only() || r % 2 == 1;
    let verts: Vec<u64> = (0..m)
        .filter(|r| in_dom(*r) && !avoid.contains(r))
        .collect();
    let mut idx = vec![None; m as usize];
    for (i, r) in verts.iter().enumerate() {
        idx[*r as usize] = Some(i);
    }
    let mut out = vec![Vec::new(); verts.len()];
    for (i, &r) in verts.iter().enumerate() {
        let (bi, b) = brs
            .iter()
            .enumerate()
            .find(|(_, b)| r % b.modulus == b.res)
            .ok_or("residue outside every branch")?;
        for x in 0..b.s {
            let n = r as i128 + (m as i128) * x as i128;
            let num = b.p * n + b.q;
            if num % b.s as i128 != 0 {
                return Err("branch not integral".to_string());
            }
            let img = (num / b.s as i128).rem_euclid(m as i128) as u64;
            if let Some(j) = idx[img as usize] {
                if !out[i].contains(&(j, bi)) {
                    out[i].push((j, bi));
                }
            }
        }
    }
    Ok((G { verts, idx, out }, brs))
}

/// Iterative Tarjan.
fn sccs(g: &G) -> Vec<Vec<usize>> {
    let n = g.verts.len();
    let mut index = vec![usize::MAX; n];
    let mut low = vec![0usize; n];
    let mut on = vec![false; n];
    let mut stack = Vec::new();
    let mut out = Vec::new();
    let mut counter = 0;
    for s in 0..n {
        if index[s] != usize::MAX {
            continue;
        }
        let mut call: Vec<(usize, usize)> = vec![(s, 0)];
        index[s] = counter;
        low[s] = counter;
        counter += 1;
        stack.push(s);
        on[s] = true;
        while let Some(&mut (v, ref mut ei)) = call.last_mut() {
            if *ei < g.out[v].len() {
                let w = g.out[v][*ei].0;
                *ei += 1;
                if index[w] == usize::MAX {
                    index[w] = counter;
                    low[w] = counter;
                    counter += 1;
                    stack.push(w);
                    on[w] = true;
                    call.push((w, 0));
                } else if on[w] {
                    low[v] = low[v].min(index[w]);
                }
            } else {
                call.pop();
                if let Some(&(u, _)) = call.last() {
                    low[u] = low[u].min(low[v]);
                }
                if low[v] == index[v] {
                    let mut comp = Vec::new();
                    loop {
                        let w = stack.pop().unwrap();
                        on[w] = false;
                        comp.push(w);
                        if w == v {
                            break;
                        }
                    }
                    out.push(comp);
                }
            }
        }
    }
    out
}

fn reaches_one(map: MapName, n0: u128) -> bool {
    let mut n = n0;
    for _ in 0..1_000_000 {
        if n == 1 {
            return true;
        }
        match map.apply(n) {
            Some(x) => n = x,
            None => return false,
        }
    }
    false
}

/// Decide the claim; Ok(proof) when the graph argument goes through.
pub fn prove(map: MapName, k: u32, avoid: &[u64]) -> Result<GraphProof, String> {
    if !(1..=16).contains(&k) {
        return Err("k must be 1..=16".to_string());
    }
    let m = 1u64 << k;
    if avoid.iter().any(|r| *r >= m) {
        return Err("class out of range".to_string());
    }
    let (g, brs) = build(map, k, avoid)?;
    let mut reports = Vec::new();
    let mut bound: u128 = 2;
    let mut checked_pq: Vec<(u64, u64)> = Vec::new();
    for comp in sccs(&g) {
        let inside = |j: usize| comp.contains(&j);
        let internal: usize = comp
            .iter()
            .map(|&v| g.out[v].iter().filter(|(j, _)| inside(*j)).count())
            .sum();
        if internal == 0 {
            continue;
        }
        let verts: Vec<u64> = comp.iter().map(|&v| g.verts[v]).collect();
        // isolated simple cycle?
        let simple = comp
            .iter()
            .all(|&v| g.out[v].iter().filter(|(j, _)| inside(*j)).count() == 1);
        if simple {
            // compose x -> (α x + β)/γ along the cycle, exactly
            let (mut a, mut bb, mut c) = (1i128, 0i128, 1i128);
            let mut v = comp[0];
            let mut ok = true;
            for _ in 0..comp.len() {
                let &(w, bi) = g.out[v].iter().find(|(j, _)| inside(*j)).unwrap();
                let b = brs[bi];
                // (p (a x + bb)/c + q)/s = (p a x + p bb + q c)/(c s)
                let na = b.p.checked_mul(a);
                let nb =
                    b.p.checked_mul(bb)
                        .and_then(|t| b.q.checked_mul(c).and_then(|u| t.checked_add(u)));
                let nc = c.checked_mul(b.s as i128);
                match (na, nb, nc) {
                    (Some(x), Some(y), Some(z)) => {
                        a = x;
                        bb = y;
                        c = z;
                    }
                    _ => {
                        ok = false;
                        break;
                    }
                }
                v = w;
            }
            if ok && a > c {
                // expanding: fixed point β/(γ-α) < 0 unless β < 0
                let den = c - a;
                let fixed_pos_int = bb % den == 0 && bb / den > 0;
                if fixed_pos_int && !reaches_one(map, (bb / den) as u128) {
                    return Err(format!(
                        "isolated expanding cycle through {:?} has a positive integer fixed point that does not reach 1",
                        verts
                    ));
                }
                reports.push(SccReport {
                    vertices: verts,
                    kind: "isolated-expanding",
                    n1: 0,
                });
                continue;
            }
        }
        // potential method
        let s_scale = comp.len() as i128 + 1;
        let mut done = None;
        for &(pp, qq) in UPPER.iter() {
            let w_of = |bi: usize| -> i128 {
                let b = brs[bi];
                let l2s = 63 - b.s.leading_zeros() as i128;
                (if b.p == 3 { pp as i128 } else { 0 }) - qq as i128 * l2s
            };
            // longest-path potentials: psi(v) >= psi(u) + S w + 1
            let mut psi = vec![0i128; g.verts.len()];
            let mut stable = false;
            for _round in 0..=comp.len() {
                let mut changed = false;
                for &u in &comp {
                    for &(v, bi) in &g.out[u] {
                        if !inside(v) {
                            continue;
                        }
                        let need = psi[u] + s_scale * w_of(bi) + 1;
                        if psi[v] < need {
                            psi[v] = need;
                            changed = true;
                        }
                    }
                }
                if !changed {
                    stable = true;
                    break;
                }
            }
            if !stable {
                continue;
            }
            // re-verify every internal edge inequality (the certificate the loop produced)
            for &u in &comp {
                for &(v, bi) in &g.out[u] {
                    if inside(v) && psi[v] < psi[u] + s_scale * w_of(bi) + 1 {
                        return Err("internal error: potential check".to_string());
                    }
                }
            }
            if !checked_pq.contains(&(pp, qq)) {
                if !three_pow_below_two_pow(qq, pp) {
                    return Err("bad convergent".to_string());
                }
                checked_pq.push((pp, qq));
            }
            // N1 = max over branches with q > 0 used inside the SCC of ceil(3 S Q q / p)
            let mut n1: u128 = 1;
            for &u in &comp {
                for &(v, bi) in &g.out[u] {
                    let b = brs[bi];
                    if inside(v) && b.q > 0 {
                        let num = 3 * s_scale as u128 * qq as u128 * b.q as u128;
                        let need = num.div_ceil(b.p as u128);
                        n1 = n1.max(need);
                    }
                }
            }
            done = Some(n1);
            break;
        }
        match done {
            Some(n1) => {
                bound = bound.max(n1);
                let kind = if simple {
                    "isolated-contracting"
                } else {
                    "contracting"
                };
                reports.push(SccReport {
                    vertices: verts,
                    kind,
                    n1,
                });
            }
            None => {
                return Err(format!(
                    "SCC {:?} has a cycle that does not contract (or is too close to 1 for the convergents tried): \
                     a Collatz-type case, not decided by the graph argument",
                    verts
                ));
            }
        }
    }
    if bound > 50_000_000 {
        return Err(format!(
            "small-value bound {} too large to check here",
            bound
        ));
    }
    for n in 1..bound {
        if map.odd_only() && n % 2 == 0 {
            continue;
        }
        if !reaches_one(map, n) {
            return Err(format!("{} does not reach 1 within the step limit", n));
        }
    }
    let list: Vec<String> = avoid.iter().map(|c| c.to_string()).collect();
    let _ = &g.idx;
    Ok(GraphProof {
        statement: format!(
            "Every nonconvergent trajectory of {} has infinitely many elements n with n mod {} in {{{}}}.",
            map.name(),
            m,
            list.join(", ")
        ),
        sccs: reports,
        bound,
    })
}
