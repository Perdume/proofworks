//! zech: shortest low-weight multiples of a primitive degree-64 CRC generator
//! through discrete logarithms in GF(2^64) (the Didier/Laigle-Chapuy idea).
//!
//! A weight-w multiple with lowest term x^0 is written
//!     (1 + sum_{z in Z1} x^z) + x^c (1 + sum_{z in Z2} x^z),   |Z1| + |Z2| = w - 2,
//! c being the smallest exponent of the second block. With g primitive, every
//! nonzero element of GF(2)[x]/g is a power of x, so the condition is
//!     log(1 + sum_{Z1} x^z) - log(1 + sum_{Z2} x^z) = c  (mod 2^64 - 1),
//! a near-collision of two sorted lists of logarithms (window N) instead of a
//! meet in the middle over all of the second block: the big side shrinks from
//! C(N, |Z2| + 1) to C(N, |Z2|). Logarithms use Pohlig-Hellman over
//! 2^64 - 1 = 3 * 5 * 17 * 257 * 641 * 65537 * 6700417 with full tables of
//! each prime-order subgroup and carry-less multiplication. Every candidate is
//! re-checked against x^e mod g before it is reported.
//!
//!   zech POLY64 W N [threads] [m1]
//!
//! Build: rustc -C opt-level=3 -C target-cpu=native zech.rs

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn clmul(a: u64, b: u64) -> (u64, u64) {
    use std::arch::x86_64::*;
    // SAFETY: pclmulqdq is checked at startup (is_x86_feature_detected).
    unsafe {
        let r = _mm_clmulepi64_si128(_mm_set_epi64x(0, a as i64), _mm_set_epi64x(0, b as i64), 0);
        (_mm_extract_epi64(r, 1) as u64, _mm_cvtsi128_si64(r) as u64)
    }
}

struct Field {
    pl: u64, // g = x^64 + pl
    mu: u64, // x^128 div g = x^64 + mu
}

impl Field {
    fn new(pl: u64) -> Field {
        // long division of x^128 by g, keep the low 64 bits of the quotient
        let g: u128 = (1u128 << 64) | pl as u128; // degree 64; x^128 does not fit: do it in two steps
        // q = x^128 / g: work on 129-bit numbers split as (hi bit, u128)
        let mut rem_hi = true; // the x^128 bit
        let mut rem: u128 = 0;
        let mut q: u128 = 0;
        for s in (0..=64).rev() {
            // is bit (64 + s) of the remainder set?
            let bit = if 64 + s == 128 { rem_hi } else { rem >> (64 + s) & 1 == 1 };
            if bit {
                q |= 1u128 << s;
                if 64 + s == 128 {
                    rem_hi = false;
                    rem ^= (pl as u128) << s; // g << s without its top bit
                } else {
                    rem ^= g << s;
                }
            }
        }
        assert!(q >> 64 == 1);
        Field { pl, mu: q as u64 }
    }
    #[inline(always)]
    fn mul(&self, a: u64, b: u64) -> u64 {
        let (h, l) = clmul(a, b);
        // Barrett: Q = H + hi(H * mu), R = L + lo(Q * pl)
        let (t, _) = clmul(h, self.mu);
        let q = h ^ t;
        let (_, ql) = clmul(q, self.pl);
        l ^ ql
    }
    fn pow(&self, a: u64, mut e: u64) -> u64 {
        let mut r = 1u64;
        let mut b = a;
        while e != 0 {
            if e & 1 == 1 {
                r = self.mul(r, b);
            }
            b = self.mul(b, b);
            e >>= 1;
        }
        r
    }
}

const M: u64 = u64::MAX; // 2^64 - 1
const PRIMES: [u64; 7] = [3, 5, 17, 257, 641, 65537, 6700417];

struct Dlog {
    f: Field,
    tables: Vec<HashMap<u64, u32>>, // gamma_p^k -> k
    crt: Vec<u128>,                 // CRT basis: e_p = (M/p) * inv(M/p mod p)
}

impl Dlog {
    fn new(f: Field) -> Dlog {
        let x = 2u64;
        let mut tables = Vec::new();
        let mut crt = Vec::new();
        for &p in &PRIMES {
            let gamma = f.pow(x, M / p);
            let mut t = HashMap::with_capacity(p as usize);
            let mut v = 1u64;
            for k in 0..p {
                t.insert(v, k as u32);
                v = f.mul(v, gamma);
            }
            assert_eq!(v, 1, "x is not of order 2^64-1: generator not primitive");
            tables.push(t);
            let mp = M / p;
            let inv = modinv(mp % p, p);
            crt.push(mp as u128 * inv as u128);
        }
        Dlog { f, tables, crt }
    }
    fn log(&self, y: u64) -> u64 {
        let mut acc: u128 = 0;
        for (i, &p) in PRIMES.iter().enumerate() {
            let h = self.f.pow(y, M / p);
            let k = *self.tables[i].get(&h).expect("element not in subgroup") as u128;
            acc = (acc + k * self.crt[i]) % M as u128;
        }
        acc as u64
    }
}

fn modinv(a: u64, m: u64) -> u64 {
    let (mut t, mut nt) = (0i128, 1i128);
    let (mut r, mut nr) = (m as i128, a as i128);
    while nr != 0 {
        let q = r / nr;
        (t, nt) = (nt, t - q * nt);
        (r, nr) = (nr, r - q * nr);
    }
    assert_eq!(r, 1);
    ((t % m as i128 + m as i128) % m as i128) as u64
}

fn parse_u64(s: &str) -> u64 {
    if let Some(h) = s.strip_prefix("0x") { u64::from_str_radix(h, 16).unwrap() } else { s.parse().unwrap() }
}

fn subsets(n: usize, m: usize, first: usize, f: &mut dyn FnMut(&[u32])) {
    // m-subsets of [1, n) with smallest element `first` (m >= 1), or {} if m == 0
    fn rec(n: usize, m: usize, start: usize, pos: &mut Vec<u32>, f: &mut dyn FnMut(&[u32])) {
        if pos.len() == m {
            f(pos);
            return;
        }
        for i in start..n {
            pos.push(i as u32);
            rec(n, m, i + 1, pos, f);
            pos.pop();
        }
    }
    let mut pos = vec![first as u32];
    if m == 0 {
        f(&[]);
        return;
    }
    rec(n, m, first + 1, &mut pos, f);
}

fn main() {
    assert!(std::is_x86_feature_detected!("pclmulqdq"));
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.len() < 3 {
        eprintln!("usage: zech POLY64 W N [threads] [m1]");
        std::process::exit(2);
    }
    let pl = parse_u64(&a[0]);
    let w = parse_u64(&a[1]) as usize;
    let n = parse_u64(&a[2]) as usize;
    let threads = a.get(3).map(|s| parse_u64(s) as usize).unwrap_or(4);
    let m1 = a.get(4).map(|s| parse_u64(s) as usize).unwrap_or((w - 1) / 2);
    let m2 = w - 2 - m1;
    assert!(w >= 3 && m1 >= m2);
    let t0 = Instant::now();
    let dl = Dlog::new(Field::new(pl));
    // self-test of the logarithm
    for e in [1u64, 2, 12345, 0xdead_beef_1234, M - 1] {
        let y = dl.f.pow(2, e);
        assert_eq!(dl.log(y), e % M);
    }
    let mut s = Vec::with_capacity(n);
    let mut v = 1u64;
    for _ in 0..n {
        s.push(v);
        v = if v >> 63 == 1 { (v << 1) ^ pl } else { v << 1 };
    }
    let binom = |n: usize, k: usize| (0..k).fold(1f64, |r, i| r * (n - i) as f64 / (i + 1) as f64);
    eprintln!("zech poly=0x{pl:x} w={w} N={n} m1={m1} m2={m2} |L1|={:.3e} |L2|={:.3e} (tables {:.1}s)", binom(n - 1, m1), binom(n - 1, m2), t0.elapsed().as_secs_f64());
    let pbits: u32 = if m1 == 0 { 32 } else { (64 / m1 as u32).min(32) };
    assert!(n < (1usize << pbits));
    let zero_hits: Mutex<Vec<Vec<u32>>> = Mutex::new(Vec::new());
    // record = (log, packed positions << 1 | side)
    let gen = |m: usize, side: u64| -> Vec<(u64, u64)> {
        if m == 0 {
            return vec![(0, side)]; // log(1) = 0, empty set
        }
        let chunks: Vec<Vec<(u64, u64)>> = std::thread::scope(|sc| {
            let hs: Vec<_> = (0..threads)
                .map(|tid| {
                    let (dl, s, zero_hits) = (&dl, &s, &zero_hits);
                    sc.spawn(move || {
                        let mut out = Vec::new();
                        for first in 1..n {
                            if first % threads != tid {
                                continue;
                            }
                            subsets(n, m, first, &mut |pos| {
                                let mut e = 1u64;
                                let mut packed = 0u64;
                                for &p in pos {
                                    e ^= s[p as usize];
                                    packed = (packed << pbits) | p as u64;
                                }
                                if e == 0 {
                                    let mut ex = vec![0u32];
                                    ex.extend_from_slice(pos);
                                    zero_hits.lock().unwrap().push(ex);
                                    return;
                                }
                                out.push((dl.log(e), (packed << 1) | side));
                            });
                        }
                        out
                    })
                })
                .collect();
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
        chunks.into_iter().flatten().collect()
    };
    let mut recs = gen(m1, 0);
    if m2 == m1 {
        // same list serves as both sides: mark every record as both
        for r in recs.iter_mut() {
            r.1 |= 1;
        }
    } else {
        recs.extend(gen(m2, 1));
    }
    eprintln!("  {} records with logs by {:.0}s", recs.len(), t0.elapsed().as_secs_f64());
    recs.sort_unstable();
    eprintln!("  sorted by {:.0}s", t0.elapsed().as_secs_f64());
    let unpack = |packed: u64, m: usize| -> Vec<u32> {
        (0..m).rev().map(|i| ((packed >> (pbits as usize * i)) & ((1u64 << pbits) - 1)) as u32).collect()
    };
    // For each right record r2 (side bit set), find left records r1 with
    // log(r1) - log(r2) = c in [1, N) (mod M).
    let mut found: Vec<Vec<u32>> = zero_hits.into_inner().unwrap();
    let len = recs.len();
    let mut cands = 0u64;
    let both = m1 == m2;
    for i in 0..len {
        let (l2, p2) = recs[i];
        if p2 & 1 == 0 && !both {
            continue;
        }
        // scan forward (circularly) while the difference stays below N
        let mut j = (i + 1) % len;
        let mut steps = 0;
        while steps + 1 < len {
            let (l1, p1) = recs[j];
            // logs lie in [0, M): (l1 - l2) mod M without overflow
            let c2 = if l1 >= l2 { l1 - l2 } else { l1 + (M - l2) };
            if c2 >= n as u64 {
                break;
            }
            if c2 >= 1 && (both || p1 & 1 == 0) {
                cands += 1;
                let z1 = unpack(p1 >> 1, m1);
                let z2 = unpack(p2 >> 1, m2);
                let c = c2 as usize;
                let mut ex: Vec<u32> = vec![0];
                ex.extend(&z1);
                ex.push(c as u32);
                let mut ok = true;
                for &z in &z2 {
                    if c + z as usize >= n {
                        ok = false;
                    }
                    ex.push((c + z as usize) as u32);
                }
                if ok {
                    let mut syn = 0u64;
                    for &e in &ex {
                        syn ^= s[e as usize];
                    }
                    assert_eq!(syn, 0, "log identity without a multiple: {ex:?}");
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
                        found.push(red.iter().map(|e| e - lo).collect());
                    }
                }
            }
            j = (j + 1) % len;
            steps += 1;
        }
    }
    found.sort();
    found.dedup();
    let secs = t0.elapsed().as_secs_f64();
    let best = found.iter().filter(|e| e.len() == w).map(|e| *e.last().unwrap()).min();
    for e in &found {
        if e.len() < w || Some(*e.last().unwrap()) == best {
            println!("HIT w={} D={} exps={}", e.len(), e.last().unwrap(), e.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
        }
    }
    let mut by_w: std::collections::BTreeMap<usize, (usize, u32)> = Default::default();
    for e in &found {
        let x = by_w.entry(e.len()).or_insert((0, u32::MAX));
        x.0 += 1;
        x.1 = x.1.min(*e.last().unwrap());
    }
    for (wt, (c, d)) in &by_w {
        println!("FOUND weight={wt} count={c} min_degree={d}");
    }
    match best {
        Some(d) => println!("RESULT poly=0x{pl:x} width=64 w={w} N={n} L_w={d} (exact: every weight-{w} multiple of degree < {n} enumerated) secs={secs:.1} candidates={cands}"),
        None => println!("RESULT poly=0x{pl:x} width=64 w={w} N={n} L_w>={n} (none of degree < {n}) secs={secs:.1} candidates={cands}"),
    }
}
