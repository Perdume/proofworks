//! hdsearch: exhaustive search for the shortest low-weight multiples of a CRC
//! polynomial, the quantity behind every entry of a CRC Hamming-distance table.
//!
//! A CRC with generator g (degree r) misses an error pattern e(x) exactly when
//! g divides e. Shifting a pattern does not change that, so every undetected
//! pattern of weight w is a shift of one whose lowest term is x^0. Let L_w be the
//! smallest degree D of a weight-w multiple 1 + x^p2 + ... + x^D of g. Then for
//! data words of k bits (codewords of k + r bits) the Hamming distance is at
//! least h exactly when k <= min_{w < h} L_w - r, which is Koopman's table entry
//! "dataword length for HD = h".
//!
//! Modes (all exhaustive below the bound N, no sampling):
//!
//!   hdsearch mitm POLY WIDTH W N [threads] [kbits]
//!       every weight-W multiple with lowest term 1 and degree < N, by meet in the
//!       middle: {0} + X (|X| = a) against B (|B| = W - 1 - a), both sides
//!       generated one value partition (top k bits) at a time from bucketed
//!       sub-tables, so memory stays at the size of the sub-tables.
//!   hdsearch tri POLY WIDTH N [threads] [mem_gb]
//!       every trinomial multiple 1 + x^a + x^b with b < N: the values x^i mod g
//!       for i < N are streamed in passes keyed by their top bits, sorted, and
//!       scanned for a pair that differs only in bit 0.
//!   hdsearch check POLY WIDTH E1 E2 ...
//!       x^E1 + x^E2 + ... mod g (prints the remainder; 0 means a multiple).
//!
//! Output lines starting with "HIT" carry an exponent list; "RESULT" lines
//! summarise. POLY is the normal (MSB-first) form without the x^WIDTH term,
//! e.g. 0xad93d23594c935a9 for Jones/Redis.
//!
//! Build: rustc -C opt-level=3 -C target-cpu=native hdsearch.rs

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

fn parse_u64(s: &str) -> u64 {
    let s = s.trim();
    if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u64::from_str_radix(&h.replace('_', ""), 16).expect("hex")
    } else {
        s.replace('_', "").parse().expect("number")
    }
}

#[derive(Clone, Copy)]
struct Crc {
    poly: u64,
    width: u32,
    mask: u64,
    top: u64,
}

impl Crc {
    fn new(poly: u64, width: u32) -> Crc {
        assert!((1..=64).contains(&width));
        let mask = if width == 64 { u64::MAX } else { (1u64 << width) - 1 };
        assert!(poly & 1 == 1, "polynomial must have a +1 term");
        Crc { poly: poly & mask, width, mask, top: 1u64 << (width - 1) }
    }
    #[inline(always)]
    fn mulx(&self, s: u64) -> u64 {
        let t = s & self.top;
        let s = (s << 1) & self.mask;
        if t != 0 { s ^ self.poly } else { s }
    }
    /// a * b mod g (both reduced), schoolbook shift-and-add.
    fn mulmod(&self, a: u64, b: u64) -> u64 {
        let mut r = 0u64;
        let mut a = a;
        let mut b = b;
        while b != 0 {
            if b & 1 == 1 {
                r ^= a;
            }
            a = self.mulx(a);
            b >>= 1;
        }
        r
    }
    /// x^e mod g.
    fn xpow(&self, e: u64) -> u64 {
        let mut r = 1u64 & self.mask;
        if self.width == 1 {
            r = 1;
        }
        let mut base = self.mulx(1);
        let mut e = e;
        while e != 0 {
            if e & 1 == 1 {
                r = self.mulmod(r, base);
            }
            base = self.mulmod(base, base);
            e >>= 1;
        }
        r
    }
    fn syndromes(&self, n: usize) -> Vec<u64> {
        let mut v = Vec::with_capacity(n);
        let mut s = 1u64;
        for _ in 0..n {
            v.push(s);
            s = self.mulx(s);
        }
        v
    }
}

fn binom(n: u64, k: u64) -> f64 {
    if k > n {
        return 0.0;
    }
    let mut r = 1.0f64;
    for i in 0..k {
        r = r * (n - i) as f64 / (i + 1) as f64;
    }
    r
}

/// Calls f(positions, value) for every m-subset of [lo, n) in lexicographic
/// order (positions ascending).
fn for_subsets(s: &[u64], lo: usize, n: usize, m: usize, f: &mut dyn FnMut(&[u32], u64)) {
    let mut pos = vec![0u32; m];
    fn rec(s: &[u64], start: usize, n: usize, depth: usize, m: usize, acc: u64, pos: &mut [u32], f: &mut dyn FnMut(&[u32], u64)) {
        if depth == m {
            f(pos, acc);
            return;
        }
        let remaining = m - depth;
        let mut i = start;
        while i + remaining <= n {
            pos[depth] = i as u32;
            rec(s, i + 1, n, depth + 1, m, acc ^ s[i], pos, f);
            i += 1;
        }
    }
    rec(s, lo, n, 0, m, 0, &mut pos, f);
}

/// All m-subsets of [1, n) bucketed by the top `kbits` bits of their value;
/// inside a bucket sorted by smallest position, descending.
struct VTable {
    m: usize,
    start: Vec<u64>, // bucket b occupies [start[b], start[b+1])
    val: Vec<u64>,
    min: Vec<u32>,
    pos: Vec<u32>, // m positions per entry
}

struct UList {
    m: usize,
    val: Vec<u64>,
    max: Vec<u32>,
    pos: Vec<u32>,
}

fn key_of(v: u64, width: u32, kbits: u32) -> usize {
    if kbits == 0 { 0 } else { (v >> (width - kbits)) as usize }
}

fn build_vtable(s: &[u64], n: usize, m: usize, width: u32, kbits: u32) -> VTable {
    let nb = 1usize << kbits;
    let mut count = vec![0u64; nb + 1];
    for_subsets(s, 1, n, m, &mut |_, v| count[key_of(v, width, kbits) + 1] += 1);
    for b in 0..nb {
        count[b + 1] += count[b];
    }
    let total = count[nb] as usize;
    let mut fill = count.clone();
    let mut val = vec![0u64; total];
    let mut min = vec![0u32; total];
    let mut pos = vec![0u32; total * m];
    for_subsets(s, 1, n, m, &mut |p, v| {
        let b = key_of(v, width, kbits);
        let i = fill[b] as usize;
        fill[b] += 1;
        val[i] = v;
        min[i] = p[0];
        pos[i * m..i * m + m].copy_from_slice(p);
    });
    // Lexicographic enumeration already gives ascending smallest position within
    // each bucket; reverse every bucket to get descending order.
    for b in 0..nb {
        let (lo, hi) = (count[b] as usize, count[b + 1] as usize);
        val[lo..hi].reverse();
        min[lo..hi].reverse();
        // reverse the position groups
        let mut i = lo;
        let mut j = hi;
        while i + 1 < j {
            j -= 1;
            for t in 0..m {
                pos.swap(i * m + t, j * m + t);
            }
            i += 1;
        }
    }
    VTable { m, start: count, val, min, pos }
}

fn build_ulist(s: &[u64], n: usize, m: usize) -> UList {
    let mut val = Vec::new();
    let mut max = Vec::new();
    let mut pos = Vec::new();
    if m == 0 {
        val.push(0);
        max.push(0);
    } else {
        for_subsets(s, 1, n, m, &mut |p, v| {
            val.push(v);
            max.push(p[m - 1]);
            pos.extend_from_slice(p);
        });
    }
    UList { m, val, max, pos }
}

/// One side of the meet in the middle: subsets X of [1, n) of size m1 + m2,
/// value = offset ^ val(X), produced as U (m1 low positions) + V (m2 high).
struct Side<'a> {
    offset: u64,
    u: UList,
    v: &'a VTable,
}

impl Side<'_> {
    /// Calls f(value, u_index, v_index) for every subset whose value's top
    /// kbits equal `t`.
    #[inline(always)]
    fn gen(&self, t: usize, width: u32, kbits: u32, f: &mut impl FnMut(u64, u32, u32)) {
        let nu = self.u.val.len();
        for ui in 0..nu {
            let base = self.u.val[ui] ^ self.offset;
            let b = t ^ key_of(base, width, kbits);
            let lo = self.v.start[b] as usize;
            let hi = self.v.start[b + 1] as usize;
            let umax = self.u.max[ui];
            let mins = &self.v.min[lo..hi];
            let vals = &self.v.val[lo..hi];
            for j in 0..mins.len() {
                if mins[j] <= umax {
                    break;
                }
                f(base ^ vals[j], ui as u32, (lo + j) as u32);
            }
        }
    }
    fn positions(&self, ui: u32, vi: u32) -> Vec<u32> {
        let mut p = Vec::with_capacity(self.u.m + self.v.m);
        let (m1, m2) = (self.u.m, self.v.m);
        p.extend_from_slice(&self.u.pos[ui as usize * m1..ui as usize * m1 + m1]);
        p.extend_from_slice(&self.v.pos[vi as usize * m2..vi as usize * m2 + m2]);
        p
    }
}

/// Pushes every value v of `vals` that has a partner v' (another entry) with
/// v ^ v' <= 1, i.e. equal or differing only in bit 0. One scatter pass into
/// 256 groups by a hash of v >> 1, then a cache-resident open-addressing table
/// per group keyed by v >> 1.
fn pairs_bit0(vals: &[u64], scratch: &mut Vec<u64>, out: &mut Vec<u64>) {
    const G: usize = 256;
    const EMPTY: u64 = u64::MAX;
    let grp = |v: u64| ((v >> 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 56) as usize;
    let mut cnt = [0usize; G + 1];
    for &v in vals {
        cnt[grp(v) + 1] += 1;
    }
    for g in 0..G {
        cnt[g + 1] += cnt[g];
    }
    scratch.clear();
    scratch.resize(vals.len(), 0);
    let mut fill = cnt;
    for &v in vals {
        let g = grp(v);
        scratch[fill[g]] = v;
        fill[g] += 1;
    }
    let mut table: Vec<u64> = Vec::new();
    for g in 0..G {
        let part = &scratch[cnt[g]..cnt[g + 1]];
        if part.is_empty() {
            continue;
        }
        let size = (part.len() * 2).next_power_of_two().max(64);
        table.clear();
        table.resize(size, EMPTY);
        let hb = size.trailing_zeros();
        let mask = size - 1;
        for &v in part {
            if v == EMPTY {
                out.push(v);
                continue;
            }
            let mut h = ((v >> 1).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) >> (64 - hb)) as usize;
            let mut matched = false;
            loop {
                let t = table[h];
                if t == EMPTY {
                    break;
                }
                if (t >> 1) == (v >> 1) {
                    out.push(t);
                    matched = true;
                }
                h = (h + 1) & mask;
            }
            table[h] = v;
            if matched {
                out.push(v);
            }
        }
    }
}

/// Splits m positions into (m1, m2) with the V table (C(n-1, m2) entries) at
/// most `vmax` entries.
fn split(n: usize, m: usize, vmax: f64) -> (usize, usize) {
    let mut m2 = m;
    while m2 > 1 && binom((n - 1) as u64, m2 as u64) > vmax {
        m2 -= 1;
    }
    (m - m2, m2)
}

fn reduce_poly(crc: &Crc, exps: &[u64]) -> u64 {
    let mut r = 0u64;
    for &e in exps {
        r ^= crc.xpow(e);
    }
    r
}

/// Symmetric difference of two position lists plus {0}: the exponents of the
/// multiple found by a match.
fn combine(a: &[u32], b: &[u32]) -> Vec<u64> {
    let mut set = BTreeSet::new();
    set.insert(0u64);
    for &x in a.iter().chain(b.iter()) {
        let x = x as u64;
        if !set.remove(&x) {
            set.insert(x);
        }
    }
    set.into_iter().collect()
}

fn mitm(crc: Crc, w: usize, n: usize, threads: usize, kbits_opt: Option<u32>, vmax: f64) {
    assert!(w >= 3, "use tri/order for w < 3");
    assert!(n >= 2 && n < u32::MAX as usize);
    let t0 = Instant::now();
    let s = crc.syndromes(n);
    let a = (w - 1) / 2;
    let b = w - 1 - a;
    let tot_a = binom((n - 1) as u64, a as u64);
    let tot_b = binom((n - 1) as u64, b as u64);
    // Partition count: aim for about 2^19 A entries per partition (a 1M-slot
    // hash table, 8 MB), never more partitions than 2^(width-1).
    // Odd w: both halves have the same size, so A_t = B_t ^ 1 and one list
    // per partition suffices (pairs v, v^1). Even w: hash the smaller A_t and
    // probe it with B_t through an L2-resident bit filter.
    let balanced = a == b && std::env::var("HD_NOSORT").is_err();
    let (a1, a2) = split(n, a, vmax);
    let (b1, b2) = split(n, b, vmax);
    let nu = binom((n - 1) as u64, a1 as u64) + if balanced { 0.0 } else { binom((n - 1) as u64, b1 as u64) };
    // Partition bits: smallest k with |A_t| <= target, then grow the target
    // (fewer partitions) while iterating U per partition would cost more than
    // a tenth of the main enumeration.
    let mut target = if balanced { (1u64 << 22) as f64 } else { (1u64 << 16) as f64 };
    let tmax = if balanced { (1u64 << 25) as f64 } else { (1u64 << 21) as f64 };
    if let Some(t) = std::env::var("HD_AT").ok().map(|s| s.parse::<f64>().unwrap()) {
        target = t;
    }
    let pick = |target: f64| {
        let mut k = 0u32;
        while k + 1 < crc.width.min(26) && tot_a / ((1u64 << k) as f64) > target {
            k += 1;
        }
        k
    };
    let mut kbits = pick(target);
    if kbits_opt.is_none() && std::env::var("HD_AT").is_err() {
        while target < tmax && (1u64 << kbits) as f64 * nu > 0.1 * tot_b {
            target *= 2.0;
            kbits = pick(target);
        }
    }
    if let Some(k) = kbits_opt {
        kbits = k;
    }
    let at = tot_a / (1u64 << kbits) as f64;
    // Filter bits: about 8 bits per A_t entry, between 2^16 and 2^23 bits.
    let fb: u32 = ((at * 8.0).log2().ceil() as u32).clamp(16, 23);
    eprintln!(
        "mitm w={w} N={n} a={a} ({a1}+{a2}) b={b} ({b1}+{b2}) kbits={kbits} |A|={tot_a:.3e} |B|={tot_b:.3e} |A_t|~{at:.0} U-overhead={:.2e} mode={} threads={threads}",
        (1u64 << kbits) as f64 * nu,
        if balanced { "sorted-list" } else { "hash-probe" }
    );
    let mut vts: Vec<VTable> = Vec::new();
    vts.push(build_vtable(&s, n, b2, crc.width, kbits));
    if !balanced && a2 != b2 {
        vts.push(build_vtable(&s, n, a2, crc.width, kbits));
    }
    let va = if !balanced && a2 != b2 { &vts[1] } else { &vts[0] };
    let side_b = Side { offset: 0, u: build_ulist(&s, n, b1), v: &vts[0] };
    let side_a = if balanced { Side { offset: 1, u: build_ulist(&s, n, 0), v: &vts[0] } } else { Side { offset: 1, u: build_ulist(&s, n, a1), v: va } };
    eprintln!("tables built in {:.1}s (U_a={}, V_a={}, U_b={}, V_b={})", t0.elapsed().as_secs_f64(), side_a.u.val.len(), side_a.v.val.len(), side_b.u.val.len(), side_b.v.val.len());

    let nparts = 1usize << kbits;
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let hits: Mutex<BTreeSet<Vec<u64>>> = Mutex::new(BTreeSet::new());
    let probes = std::sync::atomic::AtomicU64::new(0);
    let width = crc.width;
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| {
                let mut cap = 1usize << 10;
                let mut keys: Vec<u64> = vec![0; cap];
                let mut pay: Vec<u64> = vec![0; cap];
                let mut inserted: Vec<u32> = Vec::new();
                let mut local_probes = 0u64;
                // L2-resident filter in front of the hash table: one bit per
                // multiplicative hash of an A value (2^23 bits = 1 MB).
                let fbits = fb;
                let mut filt: Vec<u64> = vec![0; 1 << (fbits - 6)];
                let mut lt: Vec<u64> = Vec::new();
                let mut scratch: Vec<u64> = Vec::new();
                loop {
                    let t = next.fetch_add(1, Ordering::Relaxed);
                    if t >= nparts {
                        break;
                    }
                    if balanced {
                        lt.clear();
                        side_b.gen(t, width, kbits, &mut |v, _, _| lt.push(v));
                        local_probes += lt.len() as u64;
                        let mut want: Vec<u64> = Vec::new();
                        pairs_bit0(&lt, &mut scratch, &mut want);
                        if !want.is_empty() {
                            want.sort_unstable();
                            want.dedup();
                            let mut got: Vec<(u64, u32, u32)> = Vec::new();
                            side_b.gen(t, width, kbits, &mut |v, ui, vi| {
                                if want.binary_search(&v).is_ok() {
                                    got.push((v, ui, vi));
                                }
                            });
                            for i in 0..got.len() {
                                for j in 0..got.len() {
                                    let (vx, ux, wx) = got[i];
                                    let (vy, uy, wy) = got[j];
                                    if vx ^ vy == 1 && vx & 1 == 0 {
                                        let ex = combine(&side_b.positions(ux, wx), &side_b.positions(uy, wy));
                                        hits.lock().unwrap().insert(ex);
                                    } else if vx == vy && i < j {
                                        // X ^ Y is a multiple without the x^0 term.
                                        let mut ex = combine(&side_b.positions(ux, wx), &side_b.positions(uy, wy));
                                        ex.retain(|&e| e != 0);
                                        if let Some(&m) = ex.first() {
                                            let ex: Vec<u64> = ex.iter().map(|e| e - m).collect();
                                            hits.lock().unwrap().insert(ex);
                                        }
                                    }
                                }
                            }
                        }
                        let d = done.fetch_add(1, Ordering::Relaxed) + 1;
                        if d % (nparts / 16).max(1) == 0 {
                            eprintln!("  {d}/{nparts} partitions, {:.0}s", t0.elapsed().as_secs_f64());
                        }
                        continue;
                    }
                    // A_t into the hash table.
                    inserted.clear();
                    let mut zero_a: Vec<(u32, u32)> = Vec::new();
                    let mut a_list: Vec<(u64, u64)> = Vec::new();
                    side_a.gen(t, width, kbits, &mut |v, ui, vi| a_list.push((v, ((ui as u64) << 32) | vi as u64)));
                    let need = (a_list.len() * 2).next_power_of_two().max(1024);
                    if need > cap {
                        cap = need;
                        keys = vec![0; cap];
                        pay = vec![0; cap];
                    }
                    let hb = cap.trailing_zeros();
                    let hmask = cap - 1;
                    for &(v, p) in &a_list {
                        if v == 0 {
                            zero_a.push(((p >> 32) as u32, p as u32));
                            continue;
                        }
                        let mut h = (v.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (64 - hb)) as usize;
                        while keys[h] != 0 {
                            h = (h + 1) & hmask;
                        }
                        keys[h] = v;
                        pay[h] = p;
                        inserted.push(h as u32);
                        let f = (v.wrapping_mul(0xD6E8_FEB8_6659_FD93) >> (64 - fbits)) as usize;
                        filt[f >> 6] |= 1u64 << (f & 63);
                    }
                    // Degenerate: A value 0 means {0} + X is itself a multiple.
                    for (ui, vi) in zero_a {
                        let ex = combine(&side_a.positions(ui, vi), &[]);
                        hits.lock().unwrap().insert(ex);
                    }
                    // B_t probes.
                    let mut found: Vec<(u32, u32, u64)> = Vec::new();
                    let mut cnt = 0u64;
                    {
                        let keys = &keys;
                        let filt = &filt;
                        side_b.gen(t, width, kbits, &mut |v, ui, vi| {
                            cnt += 1;
                            let f = (v.wrapping_mul(0xD6E8_FEB8_6659_FD93) >> (64 - fbits)) as usize;
                            if filt[f >> 6] & (1u64 << (f & 63)) == 0 {
                                return;
                            }
                            let mut h = (v.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (64 - hb)) as usize;
                            loop {
                                let k = keys[h];
                                if k == 0 {
                                    break;
                                }
                                if k == v {
                                    found.push((ui, vi, pay[h]));
                                }
                                h = (h + 1) & hmask;
                            }
                        });
                    }
                    local_probes += cnt;
                    for (ui, vi, p) in found {
                        let pb = side_b.positions(ui, vi);
                        let pa = side_a.positions((p >> 32) as u32, p as u32);
                        let ex = combine(&pa, &pb);
                        if ex.len() > 1 {
                            hits.lock().unwrap().insert(ex);
                        }
                    }
                    for &h in &inserted {
                        let v = keys[h as usize];
                        let f = (v.wrapping_mul(0xD6E8_FEB8_6659_FD93) >> (64 - fbits)) as usize;
                        filt[f >> 6] = 0;
                        keys[h as usize] = 0;
                    }
                    let d = done.fetch_add(1, Ordering::Relaxed) + 1;
                    if d % (nparts / 16).max(1) == 0 {
                        eprintln!("  {d}/{nparts} partitions, {:.0}s", t0.elapsed().as_secs_f64());
                    }
                }
                probes.fetch_add(local_probes, Ordering::Relaxed);
            });
        }
    });
    let hits = hits.into_inner().unwrap();
    let secs = t0.elapsed().as_secs_f64();
    let mut best: Option<u64> = None;
    let mut by_weight: std::collections::BTreeMap<usize, (usize, u64)> = Default::default();
    for ex in &hits {
        assert_eq!(reduce_poly(&crc, ex), 0, "internal error: not a multiple {ex:?}");
        let d = *ex.last().unwrap();
        let e = by_weight.entry(ex.len()).or_insert((0, u64::MAX));
        e.0 += 1;
        e.1 = e.1.min(d);
        if ex.len() == w {
            best = Some(best.map_or(d, |b| b.min(d)));
        }
    }
    for ex in &hits {
        let d = *ex.last().unwrap();
        if ex.len() < w || Some(d) == best {
            println!("HIT w={} D={} exps={}", ex.len(), d, ex.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
        }
    }
    for (wt, (c, d)) in &by_weight {
        println!("FOUND weight={wt} count={c} min_degree={d}");
    }
    let probes = probes.load(Ordering::Relaxed);
    match best {
        Some(d) => println!(
            "RESULT poly=0x{:x} width={} w={} N={} L_w={} (exact: every weight-{} multiple of degree < {} enumerated) secs={:.1} probes={}",
            crc.poly, crc.width, w, n, d, w, n, secs, probes
        ),
        None => println!(
            "RESULT poly=0x{:x} width={} w={} N={} L_w>={} (none of degree < {}) secs={:.1} probes={}",
            crc.poly, crc.width, w, n, n, n, secs, probes
        ),
    }
}

/// Weight-3 multiples 1 + x^a + x^b with a < b < N: x^a ^ x^b == 1.
fn tri(crc: Crc, n: u64, threads: usize, mem_gb: f64) {
    let t0 = Instant::now();
    let per_pass = ((mem_gb * 1e9) / 8.0) as u64; // u64 per stored value
    let mut kbits = 0u32;
    while (n >> kbits) > per_pass {
        kbits += 1;
    }
    // Spread the partition bits evenly: use the top kbits of the value.
    let parts = 1u64 << kbits;
    eprintln!("tri N={n} passes={parts} threads={threads}");
    let chunk = n.div_ceil(threads as u64);
    // Starting points x^(j*chunk).
    let starts: Vec<u64> = (0..threads as u64).map(|j| crc.xpow(j * chunk)).collect();
    let mut hits: Vec<(u64, u64)> = Vec::new();
    let width = crc.width;
    for p in 0..parts {
        let lists: Vec<Vec<u64>> = std::thread::scope(|sc| {
            let hs: Vec<_> = (0..threads)
                .map(|j| {
                    let st = starts[j];
                    sc.spawn(move || {
                        let lo = j as u64 * chunk;
                        let hi = ((j as u64 + 1) * chunk).min(n);
                        let mut out = Vec::with_capacity(((hi.saturating_sub(lo)) / parts + 1024) as usize);
                        let mut s = st;
                        let mut i = lo;
                        while i < hi {
                            if key_of(s, width, kbits as u32) as u64 == p {
                                out.push(s);
                            }
                            s = crc.mulx(s);
                            i += 1;
                        }
                        out
                    })
                })
                .collect();
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let mut all: Vec<u64> = lists.into_iter().flatten().collect();
        all.sort_unstable();
        // x^a ^ x^b == 1: equal except bit 0. Also x^a == x^b (a != b) would be
        // a weight-2 multiple (order < N).
        for i in 1..all.len() {
            if (all[i] ^ all[i - 1]) <= 1 {
                hits.push((all[i - 1], all[i]));
            }
        }
        eprintln!("  pass {}/{} ({} values) {:.0}s", p + 1, parts, all.len(), t0.elapsed().as_secs_f64());
    }
    // Recover exponents of each hit value by one more scan.
    let mut best = u64::MAX;
    let mut results = Vec::new();
    if !hits.is_empty() {
        let wanted: BTreeSet<u64> = hits.iter().flat_map(|&(a, b)| [a, b]).collect();
        let found: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());
        std::thread::scope(|sc| {
            for j in 0..threads {
                let st = starts[j];
                let wanted = &wanted;
                let found = &found;
                sc.spawn(move || {
                    let lo = j as u64 * chunk;
                    let hi = ((j as u64 + 1) * chunk).min(n);
                    let mut s = st;
                    let mut i = lo;
                    while i < hi {
                        if wanted.contains(&s) {
                            found.lock().unwrap().push((s, i));
                        }
                        s = crc.mulx(s);
                        i += 1;
                    }
                });
            }
        });
        let found = found.into_inner().unwrap();
        for &(va, vb) in &hits {
            let ea: Vec<u64> = found.iter().filter(|f| f.0 == va).map(|f| f.1).collect();
            let eb: Vec<u64> = found.iter().filter(|f| f.0 == vb).map(|f| f.1).collect();
            for &x in &ea {
                for &y in &eb {
                    if x == y {
                        continue;
                    }
                    let (lo, hi) = (x.min(y), x.max(y));
                    let exps = if va == vb { vec![lo, hi] } else { vec![0, lo, hi] };
                    assert_eq!(reduce_poly(&crc, &exps), 0);
                    best = best.min(hi);
                    results.push(exps);
                }
            }
        }
    }
    results.sort();
    results.dedup();
    for ex in &results {
        if *ex.last().unwrap() == best {
            println!("HIT w={} D={} exps={}", ex.len(), best, ex.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
        }
    }
    println!("FOUND weight<=3 count={} min_degree={}", results.len(), if best == u64::MAX { "-".into() } else { best.to_string() });
    let secs = t0.elapsed().as_secs_f64();
    if best == u64::MAX {
        println!("RESULT poly=0x{:x} width={} w=3 N={} L_w>={} (none of degree < {}) secs={:.1}", crc.poly, crc.width, n, n, n, secs);
    } else {
        println!("RESULT poly=0x{:x} width={} w=3 N={} L_w={} (exact: every weight<=3 multiple of degree < {} enumerated) secs={:.1}", crc.poly, crc.width, n, best, n, secs);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: hdsearch mitm POLY WIDTH W N [threads] [kbits] | tri POLY WIDTH N [threads] [mem_gb] | check POLY WIDTH E...");
        std::process::exit(2);
    }
    let threads_default = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    match args[0].as_str() {
        "mitm" => {
            let crc = Crc::new(parse_u64(&args[1]), parse_u64(&args[2]) as u32);
            let w = parse_u64(&args[3]) as usize;
            let n = parse_u64(&args[4]) as usize;
            let threads = args.get(5).map(|s| parse_u64(s) as usize).unwrap_or(threads_default);
            let kbits = args.get(6).map(|s| parse_u64(s) as u32);
            let vmax = std::env::var("HD_VMAX").ok().map(|s| s.parse::<f64>().unwrap()).unwrap_or(1.2e8);
            mitm(crc, w, n, threads, kbits, vmax);
        }
        "tri" => {
            let crc = Crc::new(parse_u64(&args[1]), parse_u64(&args[2]) as u32);
            let n = parse_u64(&args[3]);
            let threads = args.get(4).map(|s| parse_u64(s) as usize).unwrap_or(threads_default);
            let mem = args.get(5).map(|s| s.parse::<f64>().unwrap()).unwrap_or(8.0);
            tri(crc, n, threads, mem);
        }
        "check" => {
            let crc = Crc::new(parse_u64(&args[1]), parse_u64(&args[2]) as u32);
            let exps: Vec<u64> = args[3..].iter().flat_map(|s| s.split(',')).filter(|s| !s.is_empty()).map(parse_u64).collect();
            let r = reduce_poly(&crc, &exps);
            println!("remainder=0x{r:x} weight={} degree={}", exps.len(), exps.iter().max().unwrap_or(&0));
            std::process::exit(if r == 0 { 0 } else { 1 });
        }
        m => {
            eprintln!("unknown mode {m}");
            std::process::exit(2);
        }
    }
}
