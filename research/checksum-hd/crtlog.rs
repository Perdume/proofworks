//! crtlog: exhaustive search for the shortest even-weight multiples of a CRC
//! generator that splits into (x+1)^e times distinct small primitive factors,
//! such as ECMA-182 = (x+1)^2 * p15a * p15b * p15c * p17.
//!
//! A weight-w multiple with lowest term x^0 is written
//!     (1 + sum_{z in Z1} x^z)  +  x^c (1 + sum_{z in Z2} x^z),   |Z1| = |Z2| = m = (w-2)/2,
//! with c the smallest exponent of the second block. Modulo h = the product of
//! the small factors, F2[x]/h is a product of fields F_{2^d}; in each one x is a
//! generator, so an element E that is a unit there has a discrete logarithm
//! (one table lookup). E1 = x^c E2 (mod h) becomes: equal "coset keys" (log
//! differences that do not depend on c) and c = pi(E1) - pi(E2) modulo the
//! order of x (CRT of the logs). So instead of the C(N, w/2) side of a plain
//! meet in the middle, both sides are the same list of C(N-1, m) elements
//! E_Z = 1 + sum x^z, matched by sorting on (key, pi). Elements that vanish in
//! some fields are kept with that zero-set in the key and matched modulo the
//! smaller order. Every candidate is then checked against the full generator
//! (which also enforces the (x+1)^e part), so only true multiples are reported.
//!
//!   crtlog POLY W N [threads] [passes] [width]   (width defaults to 64)
//!
//! Build: rustc -C opt-level=3 -C target-cpu=native crtlog.rs

use std::sync::Mutex;
use std::time::Instant;

fn parse_u64(s: &str) -> u64 {
    let s = s.trim();
    if let Some(h) = s.strip_prefix("0x") {
        u64::from_str_radix(h, 16).unwrap()
    } else {
        s.parse().unwrap()
    }
}

// ---- GF(2)[x] helpers on u128 (degree <= 64) ----
fn deg(a: u128) -> i32 {
    127 - a.leading_zeros() as i32
}
fn pmod(mut a: u128, m: u128) -> u128 {
    let dm = deg(m);
    while a != 0 && deg(a) >= dm {
        a ^= m << (deg(a) - dm);
    }
    a
}
fn pmul(a: u128, b: u128) -> u128 {
    let mut r = 0u128;
    let mut a = a;
    let mut b = b;
    while b != 0 {
        if b & 1 == 1 {
            r ^= a;
        }
        a <<= 1;
        b >>= 1;
    }
    r
}
fn pdiv(a: u128, m: u128) -> (u128, u128) {
    let mut q = 0u128;
    let mut a = a;
    let dm = deg(m);
    while a != 0 && deg(a) >= dm {
        let s = deg(a) - dm;
        q |= 1u128 << s;
        a ^= m << s;
    }
    (q, a)
}
fn pgcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        let t = pmod(a, b);
        a = b;
        b = t;
    }
    a
}
fn mulmod(a: u128, b: u128, m: u128) -> u128 {
    pmod(pmul(a, b), m)
}
fn xpow(e: u128, m: u128) -> u128 {
    let mut r = 1u128;
    let mut base = pmod(2, m);
    let mut e = e;
    while e != 0 {
        if e & 1 == 1 {
            r = mulmod(r, base, m);
        }
        base = mulmod(base, base, m);
        e >>= 1;
    }
    pmod(r, m)
}

/// Factors g by trial division with every irreducible of degree <= 24 found by
/// a sieve over x^(2^d) - x; returns (factor, multiplicity).
fn small_factors(g: u128) -> Vec<(u128, u32)> {
    let mut out = Vec::new();
    let mut rest = g;
    for d in 1..=24u32 {
        // product of all irreducibles of degree dividing d: gcd(rest, x^(2^d) - x)
        if deg(rest) < d as i32 {
            break;
        }
        let mut h = 2u128; // x
        for _ in 0..d {
            h = mulmod(h, h, rest);
        }
        let mut gg = pgcd(rest, h ^ 2);
        // strip factors of smaller degree already removed: they are gone from rest
        while deg(gg) > 0 {
            // split gg into irreducibles of degree d by trial: gg is squarefree
            // product of degree-d irreducibles (lower degrees already removed)
            let f = first_irreducible_factor(gg, d);
            let mut e = 0;
            while pmod(rest, f) == 0 {
                rest = pdiv(rest, f).0;
                e += 1;
            }
            out.push((f, e));
            gg = pdiv(gg, f).0;
            while pmod(gg, f) == 0 {
                gg = pdiv(gg, f).0;
            }
        }
    }
    assert_eq!(rest, 1, "generator has an irreducible factor of degree > 24");
    out
}

fn first_irreducible_factor(gg: u128, d: u32) -> u128 {
    if deg(gg) == d as i32 {
        return gg;
    }
    // brute force: smallest monic degree-d divisor
    for low in 0u128..(1u128 << d) {
        let f = (1u128 << d) | low;
        if f & 1 == 0 && d > 1 {
            continue;
        }
        if pmod(gg, f) == 0 {
            return f;
        }
    }
    unreachable!()
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { gcd(b, a % b) }
}
fn inv_mod(a: u64, m: u64) -> u64 {
    // extended Euclid
    let (mut t, mut nt) = (0i128, 1i128);
    let (mut r, mut nr) = (m as i128, (a % m) as i128);
    while nr != 0 {
        let q = r / nr;
        (t, nt) = (nt, t - q * nt);
        (r, nr) = (nr, r - q * nr);
    }
    assert_eq!(r, 1);
    if t < 0 {
        t += m as i128;
    }
    t as u64
}

struct Comp {
    deg: u32,
    order: u64,      // 2^deg - 1 (x primitive)
    syn: Vec<u32>,   // x^j mod p for j < N
    log: Vec<u32>,   // log table, index by element
}

struct Ctx {
    comps: Vec<Comp>,
    n: usize,
    s64: Vec<u64>, // x^j mod g (64-bit), j < N
}

/// (key, pi, modulus) for one element given per-component values.
#[inline(always)]
fn classify(ctx: &Ctx, vals: &[u32; 8]) -> (u64, u64, u64) {
    let k = ctx.comps.len();
    let mut zmask = 0u64;
    let mut t: u64 = 0;
    let mut lcm: u64 = 1;
    let mut key: u64 = 0;
    for i in 0..k {
        let v = vals[i];
        if v == 0 {
            zmask |= 1 << i;
            continue;
        }
        let c = &ctx.comps[i];
        let l = c.log[v as usize] as u64;
        let m = c.order;
        if lcm % m == 0 {
            // determined by t already: the difference is a coset invariant
            let d = (l + m - t % m) % m;
            key = key.wrapping_mul(m + 1).wrapping_add(d + 1);
        } else {
            // CRT combine t mod lcm with l mod m (coprime parts only here)
            let g = gcd(lcm, m);
            assert_eq!(g, 1, "orders must be pairwise coprime or equal");
            // t' = t + lcm * ((l - t) * inv(lcm, m) mod m)
            let k1 = ((l + m - t % m) % m) as u128 * inv_mod(lcm % m, m) as u128 % m as u128;
            t = (t as u128 + lcm as u128 * k1) as u64;
            lcm *= m;
        }
    }
    (key.wrapping_mul(1 << 8).wrapping_add(zmask), t, lcm)
}

fn for_subsets(n: usize, m: usize, lo: usize, hi: usize, f: &mut dyn FnMut(&[u32])) {
    // all m-subsets of [1, n) whose smallest element is in [lo, hi)
    let mut pos = vec![0u32; m];
    fn rec(n: usize, depth: usize, m: usize, start: usize, end: usize, pos: &mut [u32], f: &mut dyn FnMut(&[u32])) {
        if depth == m {
            f(pos);
            return;
        }
        let mut i = start;
        while i + (m - depth) <= n && i < end {
            pos[depth] = i as u32;
            rec(n, depth + 1, m, i + 1, n, pos, f);
            i += 1;
        }
    }
    if m == 0 {
        if lo <= 1 {
            f(&[]);
        }
        return;
    }
    rec(n, 0, m, lo.max(1), hi, &mut pos, f);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 3 {
        eprintln!("usage: crtlog POLY W N [threads] [passes] [width]");
        std::process::exit(2);
    }
    let poly = parse_u64(&args[0]);
    let w = parse_u64(&args[1]) as usize;
    let n = parse_u64(&args[2]) as usize;
    let threads = args.get(3).map(|s| parse_u64(s) as usize).unwrap_or(4);
    let passes = args.get(4).map(|s| parse_u64(s) as usize).unwrap_or(1).max(1);
    let width = args.get(5).map(|s| parse_u64(s) as u32).unwrap_or(64);
    assert!((8..=64).contains(&width));
    assert!(w >= 4 && w % 2 == 0, "even weights only");
    let m_ = (w - 2) / 2;
    let pbits: u32 = (64 / m_ as u32).min(32);
    assert!(n < (1usize << pbits), "N too large for {} positions packed in 64 bits", m_);
    let t0 = Instant::now();
    let g: u128 = (1u128 << width) | poly as u128;
    let fac = small_factors(g);
    let mut comps = Vec::new();
    let mut desc = Vec::new();
    for &(f, e) in &fac {
        let d = deg(f) as u32;
        desc.push(format!("deg{}^{}", d, e));
        if f == 3 {
            continue; // x + 1: enforced by the final check against g
        }
        assert_eq!(e, 1, "repeated factor other than x+1 not supported");
        let order = (1u64 << d) - 1;
        // x must be primitive: x^(order/q) != 1 for each prime q | order
        let mut o = order;
        let mut q = 2;
        let mut primes = vec![];
        while q * q <= o {
            if o % q == 0 {
                primes.push(q);
                while o % q == 0 {
                    o /= q;
                }
            }
            q += 1;
        }
        if o > 1 {
            primes.push(o);
        }
        for &p in &primes {
            assert_ne!(xpow((order / p) as u128, f), 1, "x is not primitive modulo a factor");
        }
        let mut log = vec![u32::MAX; 1 << d];
        let mut v: u128 = 1;
        let mut syn = Vec::with_capacity(n);
        for j in 0..order {
            log[v as usize] = j as u32;
            if (j as usize) < n {
                syn.push(v as u32);
            }
            v <<= 1;
            if v >> d & 1 == 1 {
                v ^= f;
            }
        }
        while syn.len() < n {
            let j = syn.len() as u64 % order;
            syn.push(xpow(j as u128, f) as u32);
        }
        comps.push(Comp { deg: d, order, syn, log });
    }
    assert!(comps.len() <= 8);
    let mut s64 = Vec::with_capacity(n);
    let mut s = 1u64;
    for _ in 0..n {
        s64.push(s);
        let top = s >> (width - 1) & 1;
        s = if width == 64 { s << 1 } else { (s << 1) & ((1u64 << width) - 1) };
        if top == 1 {
            s ^= poly;
        }
    }
    let ctx = Ctx { comps, n, s64 };
    let m = (w - 2) / 2;
    let total = {
        let mut r = 1f64;
        for i in 0..m {
            r = r * (n - 1 - i) as f64 / (i + 1) as f64;
        }
        r
    };
    eprintln!(
        "crtlog poly=0x{poly:x} factors [{}] w={w} N={n} m={m} elements={total:.3e} passes={passes} threads={threads} (setup {:.1}s)",
        desc.join(" "),
        t0.elapsed().as_secs_f64()
    );
    let _ = ctx.comps.iter().map(|c| c.deg).sum::<u32>();

    let found: Mutex<Vec<Vec<u32>>> = Mutex::new(Vec::new());
    let mut candidates_total = 0u64;
    for pass in 0..passes {
        // 1. generate records (key, pi, packed positions) for this pass
        let chunks: Vec<Vec<(u64, u64, u64)>> = std::thread::scope(|sc| {
            let hs: Vec<_> = (0..threads)
                .map(|tid| {
                    let ctx = &ctx;
                    sc.spawn(move || {
                        let mut out: Vec<(u64, u64, u64)> = Vec::new();
                        // smallest element interleaved across threads
                        for first in 1..ctx.n {
                            if first % threads != tid {
                                continue;
                            }
                            for_subsets(ctx.n, m, first, first + 1, &mut |pos| {
                                let mut vals = [0u32; 8];
                                for (i, c) in ctx.comps.iter().enumerate() {
                                    let mut v = 1u32;
                                    for &p in pos {
                                        v ^= c.syn[p as usize];
                                    }
                                    vals[i] = v;
                                }
                                let (key, pi, _) = classify(ctx, &vals);
                                let hsh = key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32;
                                if (hsh as usize) % passes != pass {
                                    return;
                                }
                                let mut packed = 0u64;
                                for &p in pos {
                                    packed = (packed << pbits) | p as u64;
                                }
                                out.push((key, pi, packed));
                            });
                            if m == 0 {
                                break;
                            }
                        }
                        out
                    })
                })
                .collect();
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let mut recs: Vec<(u64, u64, u64)> = chunks.into_iter().flatten().collect();
        let gen_s = t0.elapsed().as_secs_f64();
        recs.sort_unstable();
        eprintln!("  pass {}/{}: {} records, generated by {:.0}s, sorted by {:.0}s", pass + 1, passes, recs.len(), gen_s, t0.elapsed().as_secs_f64());
        // 2. scan groups of equal key
        let unpack = |packed: u64| -> Vec<u32> {
            let mut v = Vec::with_capacity(m);
            for i in (0..m).rev() {
                v.push(((packed >> (pbits as usize * i)) & ((1u64 << pbits) - 1)) as u32);
            }
            v
        };
        let mut i = 0;
        let mut cands = 0u64;
        let mut stats = [0u64; 2]; // in-range distinct multiples of h: even / odd count of odd exponents
        while i < recs.len() {
            let mut j = i + 1;
            while j < recs.len() && recs[j].0 == recs[i].0 {
                j += 1;
            }
            if j - i >= 2 {
                let zmask = recs[i].0 & 0xff;
                // modulus for this zero-set: lcm of the orders of nonzero comps
                let mut md = 1u64;
                for (ci, c) in ctx.comps.iter().enumerate() {
                    if zmask >> ci & 1 == 0 && md % c.order != 0 {
                        md *= c.order;
                    }
                }
                let grp = &recs[i..j];
                for a in 0..grp.len() {
                    for b in 0..grp.len() {
                        if a == b {
                            continue;
                        }
                        // E_a = x^c E_b  =>  c = pi_a - pi_b (mod md)
                        let delta = (grp[a].1 + md - grp[b].1 % md) % md;
                        let mut c = if delta == 0 { md } else { delta };
                        while (c as usize) < ctx.n {
                            cands += 1;
                            let z1 = unpack(grp[a].2);
                            let z2 = unpack(grp[b].2);
                            let mut ex: Vec<u32> = vec![0];
                            ex.extend(&z1);
                            ex.push(c as u32);
                            let mut ok = true;
                            for &z in &z2 {
                                let e = c as usize + z as usize;
                                if e >= ctx.n {
                                    ok = false;
                                    break;
                                }
                                ex.push(e as u32);
                            }
                            if ok {
                                let mut srt = ex.clone();
                                srt.sort_unstable();
                                srt.dedup();
                                if srt.len() == ex.len() {
                                    let odd = ex.iter().filter(|&&e| e & 1 == 1).count();
                                    stats[if odd % 2 == 0 { 0 } else { 1 }] += 1;
                                }
                                let mut syn = 0u64;
                                for &e in &ex {
                                    syn ^= ctx.s64[e as usize];
                                }
                                if syn == 0 {
                                    // cancel repeated exponents (lower weight multiple)
                                    ex.sort_unstable();
                                    let mut red: Vec<u32> = Vec::new();
                                    for e in ex {
                                        if red.last() == Some(&e) {
                                            red.pop();
                                        } else {
                                            red.push(e);
                                        }
                                    }
                                    if red.len() >= 2 {
                                        let lo = red[0];
                                        let red: Vec<u32> = red.iter().map(|e| e - lo).collect();
                                        found.lock().unwrap().push(red);
                                    }
                                }
                            }
                            c += md;
                        }
                    }
                }
            }
            i = j;
        }
        candidates_total += cands;
        eprintln!("  pass {}/{}: {} candidates checked ({} full-weight multiples of h in range: {} with an even number of odd exponents, {} odd), {:.0}s", pass + 1, passes, cands, stats[0] + stats[1], stats[0], stats[1], t0.elapsed().as_secs_f64());
    }
    let mut found = found.into_inner().unwrap();
    found.sort();
    found.dedup();
    let secs = t0.elapsed().as_secs_f64();
    let best = found.iter().filter(|e| e.len() == w).map(|e| *e.last().unwrap()).min();
    let mut by_w: std::collections::BTreeMap<usize, (usize, u32)> = Default::default();
    for e in &found {
        let x = by_w.entry(e.len()).or_insert((0, u32::MAX));
        x.0 += 1;
        x.1 = x.1.min(*e.last().unwrap());
    }
    for e in &found {
        if e.len() < w || Some(*e.last().unwrap()) == best {
            println!("HIT w={} D={} exps={}", e.len(), e.last().unwrap(), e.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
        }
    }
    for (wt, (c, d)) in &by_w {
        println!("FOUND weight={wt} count={c} min_degree={d}");
    }
    match best {
        Some(d) => println!("RESULT poly=0x{poly:x} width={width} w={w} N={n} L_w={d} (exact: every weight-{w} multiple of degree < {n} enumerated) secs={secs:.1} candidates={candidates_total}"),
        None => println!("RESULT poly=0x{poly:x} width={width} w={w} N={n} L_w>={n} (none of degree < {n}) secs={secs:.1} candidates={candidates_total}"),
    }
}
