//! hdfast: a second exhaustive search for the shortest weight-w multiples of a
//! CRC generator. It answers the same question as `hdsearch mitm` with
//! independent code and a different data layout, and it is several times
//! faster on the large even-weight cells of OP-20.
//!
//! A CRC with generator g misses an error pattern e(x) exactly when g divides
//! e. Every weight-w multiple with lowest term x^0 is {0} + X + Y, where X holds
//! its a smallest nonzero exponents and Y the b largest (a = (w-1)/2 rounded
//! down, b = w-1-a), and then
//!
//!     1 + val(X) = val(Y),   val(S) = sum_{e in S} x^e mod g.
//!
//! The values are split into 2^k partitions by their top k bits. For each
//! partition t:
//!   1. every X with key(1 + val X) = t goes into a fingerprint filter that
//!      fits in L2 (four 16-bit fingerprints per 64-bit slot; a slot that
//!      overflows gets a wildcard that lets every probe through);
//!   2. every Y with key(val Y) = t probes it (AVX-512 gathers, or a scalar
//!      loop where AVX-512 is missing);
//!   3. the values that pass the filter are checked exactly by generating the
//!      X side of the partition again, and each multiple is re-verified
//!      against x^e mod g before it is reported.
//! Both sides are generated per partition from bucketed sub-tables: Y = U + V
//! with U its lower b1 positions and V its upper b2 positions. The V table
//! holds every b2-subset bucketed by key, each bucket sorted by smallest
//! position (descending), so a U entry visits one bucket and stops at the
//! first V entry that does not lie entirely above it. X = P + Q likewise.
//!
//! With --lo LO only multiples of degree in [LO, N) are enumerated (the top
//! position of Y, which is the degree, is >= LO): the continuation of an
//! earlier search that found nothing below LO. Without it every degree below
//! N is covered and the RESULT line reads like hdsearch's.
//!
//!   hdfast POLY WIDTH W N [--lo LO] [--threads T] [--kbits K] [--slots LOG2]
//!          [--at ENTRIES] [--b2 M] [--a2 M] [--mem GB] [--scalar]
//!
//! Output: HIT lines (exponent lists), FOUND per weight, and one RESULT line.
//! Build: rustc -C opt-level=3 -C target-cpu=native hdfast.rs

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

fn parse_u64(s: &str) -> u64 {
    let s = s.trim().replace('_', "");
    match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        Some(h) => u64::from_str_radix(h, 16).expect("hex number"),
        None => s.parse().expect("number"),
    }
}

/// x * v mod g, g = x^width + poly.
fn mulx(v: u64, poly: u64, width: u32) -> u64 {
    let mask = if width == 64 { u64::MAX } else { (1u64 << width) - 1 };
    let carry = (v >> (width - 1)) & 1;
    let v = (v << 1) & mask;
    if carry == 1 { v ^ (poly & mask) } else { v }
}

/// x^e mod g by square-and-multiply (shift-and-add products).
fn xpow(e: u64, poly: u64, width: u32) -> u64 {
    let mul = |a: u64, b: u64| {
        let (mut r, mut a, mut b) = (0u64, a, b);
        while b != 0 {
            if b & 1 == 1 {
                r ^= a;
            }
            a = mulx(a, poly, width);
            b >>= 1;
        }
        r
    };
    let (mut r, mut base, mut e) = (1u64, mulx(1, poly, width), e);
    while e != 0 {
        if e & 1 == 1 {
            r = mul(r, base);
        }
        base = mul(base, base);
        e >>= 1;
    }
    r
}

/// x^(shift + i) mod g for i in [0, n): g = x^width + poly.
fn powers(poly: u64, width: u32, n: usize, shift: u64) -> Vec<u64> {
    assert!((1..=64).contains(&width) && poly & 1 == 1);
    let mask = if width == 64 { u64::MAX } else { (1u64 << width) - 1 };
    let poly = poly & mask;
    let mut out = Vec::with_capacity(n);
    let mut v = xpow(shift, poly, width);
    for _ in 0..n {
        out.push(v);
        let carry = (v >> (width - 1)) & 1;
        v = (v << 1) & mask;
        if carry == 1 {
            v ^= poly;
        }
    }
    out
}

/// Exact binomial coefficient (u128; callers check the range they need).
fn binom(n: u64, k: u64) -> u128 {
    if k > n {
        return 0;
    }
    let k = k.min(n - k);
    let mut r: u128 = 1;
    for i in 0..k {
        r = r * (n - i) as u128 / (i + 1) as u128;
    }
    r
}

/// Calls f(positions, value, colex_rank) for every m-subset of [1, n) whose
/// largest element is >= lo_max, in lexicographic order (smallest element
/// first). colex_rank = sum_i C(e_i - 1, i) over the elements e_1 < ... < e_m.
fn each_subset(s: &[u64], n: usize, m: usize, lo_max: usize, f: &mut dyn FnMut(&[u16], u64, u64)) {
    let mut pos = vec![0u16; m];
    let bc: Vec<Vec<u64>> = (0..=n).map(|x| (0..=m).map(|k| binom(x as u64, k as u64).min(u64::MAX as u128) as u64).collect()).collect();
    #[allow(clippy::too_many_arguments)]
    fn rec(s: &[u64], n: usize, m: usize, lo_max: usize, depth: usize, start: usize, acc: u64, rank: u64, pos: &mut [u16], bc: &[Vec<u64>], f: &mut dyn FnMut(&[u16], u64, u64)) {
        if depth == m {
            f(pos, acc, rank);
            return;
        }
        let left = m - depth; // elements still to place, this one included
        let mut i = start;
        while i + left <= n {
            // the last element must reach lo_max
            if left == 1 && i < lo_max {
                i = lo_max.max(i);
                continue;
            }
            pos[depth] = i as u16;
            rec(s, n, m, lo_max, depth + 1, i + 1, acc ^ s[i], rank + bc[i - 1][depth + 1], pos, bc, f);
            i += 1;
        }
    }
    if m == 0 {
        f(&[], 0, 0);
        return;
    }
    rec(s, n, m, lo_max, 0, 1, 0, 0, &mut pos, &bc, f);
}

/// Inverse of the colex rank of each_subset.
fn unrank(mut r: u64, m: usize) -> Vec<u16> {
    let mut out = vec![0u16; m];
    for i in (1..=m).rev() {
        // largest c with C(c, i) <= r
        let mut c = i as u64 - 1;
        while binom(c + 1, i as u64) <= r as u128 {
            c += 1;
        }
        r -= binom(c, i as u64) as u64;
        out[i - 1] = (c + 1) as u16;
    }
    out
}

/// The outer side of a generator: every m-subset (no bucketing), with its
/// value (plus an offset: 1 for the X side), its largest position, its rank.
struct Outer {
    m: usize,
    val: Vec<u64>,
    max: Vec<u16>,
    rank: Vec<u64>,
}

fn build_outer(s: &[u64], n: usize, m: usize, offset: u64) -> Outer {
    let mut o = Outer { m, val: Vec::new(), max: Vec::new(), rank: Vec::new() };
    each_subset(s, n, m, 0, &mut |p, v, r| {
        o.val.push(v ^ offset);
        o.max.push(if m == 0 { 0 } else { p[m - 1] });
        o.rank.push(r);
    });
    o
}

/// The inner side: every m-subset of [1, n) with largest element >= lo_max,
/// bucketed by the top k bits of its value; inside a bucket by smallest
/// position, descending. `rank` is the colex rank minus `base`: the subsets
/// with largest element >= lo_max are exactly the ranks from
/// `base = C(lo_max - 1, m)` on, so the offset rank is below the table size
/// and fits 32 bits whenever the table does (the plain rank need not: a thin
/// chunk [lo, lo + 1) of a long search has few subsets but ranks up to C(lo, m)).
struct Inner {
    m: usize,
    start: Vec<u32>,
    val: Vec<u64>,
    min: Vec<u16>,
    base: u64,
    rank: Vec<u32>,
}

fn build_inner(s: &[u64], n: usize, m: usize, lo_max: usize, kshift: u32, kbits: u32) -> Inner {
    assert!(m >= 1);
    let nb = 1usize << kbits;
    let key = |v: u64| if kbits == 0 { 0 } else { (v >> kshift) as usize };
    let mut cnt = vec![0u32; nb + 1];
    let mut total: u64 = 0;
    each_subset(s, n, m, lo_max, &mut |_, v, _| {
        cnt[key(v) + 1] += 1;
        total += 1;
    });
    assert!(total < u32::MAX as u64, "inner table too large for 32-bit indices");
    for b in 0..nb {
        cnt[b + 1] += cnt[b];
    }
    let total = total as usize;
    let base = if lo_max > 1 { binom((lo_max - 1) as u64, m as u64) as u64 } else { 0 };
    let mut fill = cnt.clone();
    let mut val = vec![0u64; total];
    let mut min = vec![0u16; total];
    let mut rank = vec![0u32; total];
    each_subset(s, n, m, lo_max, &mut |p, v, r| {
        let b = key(v);
        let i = fill[b] as usize;
        fill[b] += 1;
        val[i] = v;
        min[i] = p[0];
        assert!(r >= base && r - base < u32::MAX as u64);
        rank[i] = (r - base) as u32;
    });
    for b in 0..nb {
        let (lo, hi) = (cnt[b] as usize, cnt[b + 1] as usize);
        val[lo..hi].reverse();
        min[lo..hi].reverse();
        rank[lo..hi].reverse();
    }
    Inner { m, start: cnt, val, min, base, rank }
}

/// Bit layout of a value: [key: k bits][slot index: s bits][fingerprint: f bits][rest].
#[derive(Clone, Copy)]
struct Layout {
    kbits: u32,
    kshift: u32,
    ishift: u32,
    imask: u64,
    fshift: u32,
    fmask: u64,
}

impl Layout {
    fn new(width: u32, kbits: u32, slots_log2: u32) -> Layout {
        assert!(kbits < width);
        let s = slots_log2.min(width - kbits);
        let f = 15.min(width - kbits - s);
        Layout {
            kbits,
            kshift: width - kbits,
            ishift: width - kbits - s,
            imask: (1u64 << s) - 1,
            fshift: width - kbits - s - f,
            fmask: (1u64 << f) - 1,
        }
    }
    #[inline(always)]
    fn key(&self, v: u64) -> usize {
        if self.kbits == 0 { 0 } else { (v >> self.kshift) as usize }
    }
    #[inline(always)]
    fn slot(&self, v: u64) -> usize {
        ((v >> self.ishift) & self.imask) as usize
    }
    #[inline(always)]
    fn fp(&self, v: u64) -> u64 {
        ((v >> self.fshift) & self.fmask) | 0x8000
    }
}

const WILD: u64 = 0x0001;

#[inline(always)]
fn insert(tab: &mut [u64], touched: &mut Vec<u32>, i: usize, f: u64) {
    let w = tab[i];
    if w == 0 {
        touched.push(i as u32);
        tab[i] = f;
        return;
    }
    for l in 1..4 {
        if (w >> (16 * l)) & 0xFFFF == 0 {
            tab[i] = w | (f << (16 * l));
            return;
        }
    }
    // four entries already: lane 3 becomes a wildcard (every probe passes)
    tab[i] = (w & 0x0000_FFFF_FFFF_FFFF) | (WILD << 48);
}

#[inline(always)]
fn passes(w: u64, f: u64) -> bool {
    for l in 0..4 {
        let x = (w >> (16 * l)) & 0xFFFF;
        if x == f || x == WILD {
            return true;
        }
    }
    false
}

/// Scalar probe of one bucket prefix. Returns the number of probes.
#[allow(clippy::too_many_arguments)]
fn scan_scalar(val: &[u64], min: &[u16], uval: u64, umax: u16, tab: &[u64], lay: &Layout, cands: &mut Vec<(u64, u32)>, base: u32) -> u64 {
    let mut n = 0u64;
    for j in 0..val.len() {
        if min[j] <= umax {
            break;
        }
        n += 1;
        let x = uval ^ val[j];
        if passes(tab[lay.slot(x)], lay.fp(x)) {
            cands.push((x, base + j as u32));
        }
    }
    n
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512bw,avx512vl,avx512dq")]
#[allow(clippy::too_many_arguments)]
unsafe fn scan_avx512(val: *const u64, min: *const u16, len: usize, uval: u64, umax: u16, tab: *const u64, lay: &Layout, cands: &mut Vec<(u64, u32)>, base: u32) -> u64 {
    use std::arch::x86_64::*;
    let uv = _mm512_set1_epi64(uval as i64);
    let um = _mm_set1_epi16(umax as i16);
    let sidx = _mm_cvtsi64_si128(lay.ishift as i64);
    let sfp = _mm_cvtsi64_si128(lay.fshift as i64);
    let imask = _mm512_set1_epi64(lay.imask as i64);
    let fmask = _mm512_set1_epi64(lay.fmask as i64);
    let occ = _mm512_set1_epi64(0x8000);
    let wild = _mm512_set1_epi16(WILD as i16);
    // replicate the low 16 bits of every 64-bit lane into its four 16-bit lanes
    let lo = 0x0100_0100_0100_0100u64 as i64;
    let hi = 0x0908_0908_0908_0908u64 as i64;
    let shuf = _mm512_set_epi64(hi, lo, hi, lo, hi, lo, hi, lo);
    let mut j = 0usize;
    let mut n = 0u64;
    while j < len {
        let rem = len - j;
        let lanes: u8 = if rem >= 8 { 0xFF } else { ((1u32 << rem) - 1) as u8 };
        let m = _mm_maskz_loadu_epi16(lanes, min.add(j) as *const i16);
        let valid: u8 = _mm_mask_cmpgt_epu16_mask(lanes, m, um);
        if valid == 0 {
            break;
        }
        let v = _mm512_maskz_loadu_epi64(valid, val.add(j) as *const i64);
        let x = _mm512_xor_si512(v, uv);
        let idx = _mm512_and_si512(_mm512_srl_epi64(x, sidx), imask);
        let fp = _mm512_or_si512(_mm512_and_si512(_mm512_srl_epi64(x, sfp), fmask), occ);
        let fp4 = _mm512_shuffle_epi8(fp, shuf);
        let slot = _mm512_mask_i64gather_epi64::<8>(_mm512_setzero_si512(), valid, idx, tab as *const i64);
        let e: u32 = _mm512_cmpeq_epi16_mask(slot, fp4) | _mm512_cmpeq_epi16_mask(slot, wild);
        if e != 0 {
            let mut xs = [0u64; 8];
            _mm512_storeu_si512(xs.as_mut_ptr() as *mut _, x);
            for (i, &xv) in xs.iter().enumerate() {
                if (e >> (4 * i)) & 0xF != 0 && valid >> i & 1 == 1 {
                    cands.push((xv, base + (j + i) as u32));
                }
            }
        }
        n += valid.count_ones() as u64;
        if valid != 0xFF {
            break;
        }
        j += 8;
    }
    n
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn scan(simd: bool, val: &[u64], min: &[u16], uval: u64, umax: u16, tab: &[u64], lay: &Layout, cands: &mut Vec<(u64, u32)>, base: u32) -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        if simd {
            // SAFETY: simd is set only when the CPU reports avx512f/bw/vl/dq
            // (avx512_ok); the kernel reads val/min below len only, with
            // masked loads, and gathers table slots below tab.len() (indices
            // are masked to the slot count).
            return unsafe { scan_avx512(val.as_ptr(), min.as_ptr(), val.len(), uval, umax, tab.as_ptr(), lay, cands, base) };
        }
    }
    let _ = simd;
    scan_scalar(val, min, uval, umax, tab, lay, cands, base)
}

#[inline(always)]
fn prefetch(p: *const u8) {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        std::arch::x86_64::_mm_prefetch::<{ std::arch::x86_64::_MM_HINT_T0 }>(p as *const i8);
    }
}

struct Side<'a> {
    outer: &'a Outer,
    inner: &'a Inner,
}

impl Side<'_> {
    fn positions(&self, oi: usize, ii: usize) -> Vec<u32> {
        let mut p: Vec<u32> = Vec::with_capacity(self.outer.m + self.inner.m);
        p.extend(unrank(self.outer.rank[oi], self.outer.m).iter().map(|&x| x as u32));
        p.extend(unrank(self.inner.base + self.inner.rank[ii] as u64, self.inner.m).iter().map(|&x| x as u32));
        p
    }
    fn value(&self, oi: usize, ii: usize) -> u64 {
        self.outer.val[oi] ^ self.inner.val[ii]
    }
}

fn symdiff0(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut set = BTreeSet::new();
    set.insert(0u32);
    for &x in a.iter().chain(b.iter()) {
        if !set.remove(&x) {
            set.insert(x);
        }
    }
    set.into_iter().collect()
}

struct Opts {
    poly: u64,
    width: u32,
    w: usize,
    n: usize,
    lo: usize,
    threads: usize,
    kbits: Option<u32>,
    slots_log2: u32,
    at: f64,
    b2: Option<usize>,
    a2: Option<usize>,
    mem: f64,
    scalar: bool,
}

fn usage() -> ! {
    eprintln!("usage: hdfast POLY WIDTH W N [--lo LO] [--threads T] [--kbits K] [--slots LOG2] [--at ENTRIES] [--b2 M] [--a2 M] [--mem GB] [--scalar]");
    std::process::exit(2);
}

fn parse_opts() -> Opts {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.len() < 4 {
        usage();
    }
    let mut o = Opts {
        poly: parse_u64(&a[0]),
        width: parse_u64(&a[1]) as u32,
        w: parse_u64(&a[2]) as usize,
        n: parse_u64(&a[3]) as usize,
        lo: 0,
        threads: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4),
        kbits: None,
        slots_log2: 17,
        at: 0.45,
        b2: None,
        a2: None,
        mem: 11.0,
        scalar: false,
    };
    let mut i = 4;
    while i < a.len() {
        let v = a.get(i + 1).cloned();
        match a[i].as_str() {
            "--lo" => o.lo = parse_u64(&v.unwrap_or_else(|| usage())) as usize,
            "--threads" => o.threads = parse_u64(&v.unwrap_or_else(|| usage())) as usize,
            "--kbits" => o.kbits = Some(parse_u64(&v.unwrap_or_else(|| usage())) as u32),
            "--slots" => o.slots_log2 = parse_u64(&v.unwrap_or_else(|| usage())) as u32,
            "--at" => o.at = v.unwrap_or_else(|| usage()).parse().expect("--at"),
            "--b2" => o.b2 = Some(parse_u64(&v.unwrap_or_else(|| usage())) as usize),
            "--a2" => o.a2 = Some(parse_u64(&v.unwrap_or_else(|| usage())) as usize),
            "--mem" => o.mem = v.unwrap_or_else(|| usage()).parse().expect("--mem"),
            "--scalar" => {
                o.scalar = true;
                i += 1;
                continue;
            }
            _ => usage(),
        }
        i += 2;
    }
    assert!(o.w >= 3, "weights below 3: use the order of x");
    assert!(o.n >= 2 && o.n < u16::MAX as usize, "N must be below 65535");
    o
}

/// Number of m-subsets of [1, n) with largest element >= lo.
fn count_inner(n: usize, m: usize, lo: usize) -> u128 {
    let all = binom((n - 1) as u64, m as u64);
    let below = if lo > 1 { binom((lo - 1) as u64, m as u64) } else { 0 };
    all - below
}

fn main() {
    let o = parse_opts();
    let t0 = Instant::now();
    let (w, n, width) = (o.w, o.n, o.width);
    let lo = o.lo.max(w - 1); // a weight-w polynomial has degree >= w - 1
    // Y's top position is the degree: V (which holds it) is restricted only
    // when a real lower end is asked for, so that it can serve the X side too.
    let vlo = if lo > w - 1 { lo } else { 0 };
    // Values are searched as x^(MIX + e) mod g instead of x^e: multiplying by
    // x^MIX is a linear bijection, so 1 + val(X) = val(Y) holds for one exactly
    // when it holds for the other, and it spreads the low exponents (x^e with
    // e < width has a single bit) over every bit the filter looks at.
    const MIX: u64 = 0x9E37_79B9_7F4A_7C15;
    let s = powers(o.poly, width, n, 0);
    let sm = powers(o.poly, width, n, MIX);
    let one = sm[0];
    let a = (w - 1) / 2;
    let b = w - 1 - a;
    let entry_bytes = 14.0;
    let budget = o.mem * 1e9;
    let fits = |c: u128, room: f64| c < u32::MAX as u128 && c as f64 * entry_bytes <= room;
    // V: the largest b2 whose table fits (b2 = b would leave U empty)
    let b2 = o.b2.unwrap_or_else(|| {
        let mut m = b;
        while m > 1 && !fits(count_inner(n, m, vlo), 0.8 * budget) {
            m -= 1;
        }
        m
    });
    let b1 = b - b2;
    let vbytes = count_inner(n, b2, vlo) as f64 * entry_bytes;
    // Q for the X side: V's own table when it holds the same subsets
    let a2 = o.a2.unwrap_or_else(|| {
        let mut m = a;
        while m > 1 && !(m == b2 && vlo == 0) && !fits(count_inner(n, m, 0), budget - vbytes) {
            m -= 1;
        }
        m
    });
    let a1 = a - a2;
    let tot_a = binom((n - 1) as u64, a as u64) as f64;
    let tot_b = count_inner(n, b, vlo) as f64;
    let slots = 1usize << o.slots_log2;
    let target = o.at * slots as f64;
    let kbits = o.kbits.unwrap_or_else(|| {
        let mut k = 0u32;
        while k < 26 && k + o.slots_log2 + 8 < width && tot_a / ((1u64 << k) as f64) > target {
            k += 1;
        }
        k
    });
    let lay = Layout::new(width, kbits, o.slots_log2);
    let simd = !o.scalar && avx512_ok();
    eprintln!(
        "hdfast w={w} N={n} lo={lo} a={a} ({a1}+{a2}) b={b} ({b1}+{b2}) kbits={kbits} slots=2^{} |X|={tot_a:.3e} |Y|={tot_b:.3e} |X_t|~{:.0} threads={} {}",
        o.slots_log2,
        tot_a / (1u64 << kbits) as f64,
        o.threads,
        if simd { "avx512" } else { "scalar" }
    );
    // tables
    let u_list = build_outer(&sm, n, b1, 0);
    let v_tab = build_inner(&sm, n, b2, vlo, lay.kshift, kbits);
    let p_list = build_outer(&sm, n, a1, one);
    assert!(a2 >= 1, "the X side needs a bucketed part");
    let shared = a2 == b2 && vlo == 0;
    let q_own: Option<Inner> = if shared { None } else { Some(build_inner(&sm, n, a2, 0, lay.kshift, kbits)) };
    let q_tab: &Inner = q_own.as_ref().unwrap_or(&v_tab);
    eprintln!(
        "tables in {:.1}s: U={} V={} P={} Q={}{}",
        t0.elapsed().as_secs_f64(),
        u_list.val.len(),
        v_tab.val.len(),
        p_list.val.len(),
        q_tab.val.len(),
        if shared { " (shared with V)" } else { "" }
    );
    let side_x = Side { outer: &p_list, inner: q_tab };
    let side_y = Side { outer: &u_list, inner: &v_tab };

    let nparts = 1usize << kbits;
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let probes = AtomicU64::new(0);
    let inserted = AtomicU64::new(0);
    let ncands = AtomicU64::new(0);
    let found: Mutex<BTreeSet<Vec<u32>>> = Mutex::new(BTreeSet::new());
    let tl = Instant::now();
    std::thread::scope(|sc| {
        for _ in 0..o.threads {
            sc.spawn(|| {
                let mut tab = vec![0u64; slots];
                let mut touched: Vec<u32> = Vec::new();
                let mut cands: Vec<(u64, u32)> = Vec::new();
                let mut cand_u: Vec<(usize, usize)> = Vec::new(); // (start in cands, u index)
                let (mut my_probes, mut my_ins, mut my_cands) = (0u64, 0u64, 0u64);
                loop {
                    let t = next.fetch_add(1, Ordering::Relaxed);
                    if t >= nparts {
                        break;
                    }
                    // 1. X side into the filter
                    for pi in 0..p_list.val.len() {
                        let pv = p_list.val[pi];
                        let pm = p_list.max[pi];
                        let bk = t ^ lay.key(pv);
                        let (s0, s1) = (q_tab.start[bk] as usize, q_tab.start[bk + 1] as usize);
                        for qi in s0..s1 {
                            if q_tab.min[qi] <= pm {
                                break;
                            }
                            let x = pv ^ q_tab.val[qi];
                            insert(&mut tab, &mut touched, lay.slot(x), lay.fp(x));
                            my_ins += 1;
                        }
                    }
                    // 2. Y side probes
                    cands.clear();
                    cand_u.clear();
                    let nu = u_list.val.len();
                    const PF: usize = 8;
                    for ui in 0..nu {
                        if ui + PF < nu {
                            let bk = t ^ lay.key(u_list.val[ui + PF]);
                            let st = v_tab.start[bk] as usize;
                            prefetch(v_tab.val.as_ptr().wrapping_add(st) as *const u8);
                            prefetch(v_tab.min.as_ptr().wrapping_add(st) as *const u8);
                        }
                        if ui + 2 * PF < nu {
                            let bk = t ^ lay.key(u_list.val[ui + 2 * PF]);
                            prefetch(v_tab.start.as_ptr().wrapping_add(bk) as *const u8);
                        }
                        let uv = u_list.val[ui];
                        let um = u_list.max[ui];
                        let bk = t ^ lay.key(uv);
                        let (s0, s1) = (v_tab.start[bk] as usize, v_tab.start[bk + 1] as usize);
                        if s0 == s1 || v_tab.min[s0] <= um {
                            continue;
                        }
                        let before = cands.len();
                        my_probes += scan(simd, &v_tab.val[s0..s1], &v_tab.min[s0..s1], uv, um, &tab, &lay, &mut cands, s0 as u32);
                        if cands.len() > before {
                            cand_u.push((before, ui));
                        }
                    }
                    // 3. exact check of the values that passed the filter
                    if !cands.is_empty() {
                        my_cands += cands.len() as u64;
                        let mut want: Vec<u64> = cands.iter().map(|c| c.0).collect();
                        want.sort_unstable();
                        want.dedup();
                        let mut bits = [0u64; 1024]; // 2^16-bit prefilter on the low bits
                        for &x in &want {
                            bits[(x as usize >> 6) & 1023] |= 1u64 << (x & 63);
                        }
                        let mut hits: Vec<(u64, usize, usize)> = Vec::new(); // (value, p index, q index)
                        for pi in 0..p_list.val.len() {
                            let pv = p_list.val[pi];
                            let pm = p_list.max[pi];
                            let bk = t ^ lay.key(pv);
                            let (s0, s1) = (q_tab.start[bk] as usize, q_tab.start[bk + 1] as usize);
                            for qi in s0..s1 {
                                if q_tab.min[qi] <= pm {
                                    break;
                                }
                                let x = pv ^ q_tab.val[qi];
                                if bits[(x as usize >> 6) & 1023] >> (x & 63) & 1 == 1 && want.binary_search(&x).is_ok() {
                                    hits.push((x, pi, qi));
                                }
                            }
                        }
                        if !hits.is_empty() {
                            hits.sort_unstable();
                            for (k, &(start, ui)) in cand_u.iter().enumerate() {
                                let end = cand_u.get(k + 1).map_or(cands.len(), |c| c.0);
                                for &(x, vi) in &cands[start..end] {
                                    let lo_i = hits.partition_point(|h| h.0 < x);
                                    for &(hx, pi, qi) in &hits[lo_i..] {
                                        if hx != x {
                                            break;
                                        }
                                        let py = side_y.positions(ui, vi as usize);
                                        let px = side_x.positions(pi, qi);
                                        debug_assert_eq!(side_x.value(pi, qi), side_y.value(ui, vi as usize));
                                        let ex = symdiff0(&px, &py);
                                        let mut r = 0u64;
                                        for &e in &ex {
                                            r ^= s[e as usize];
                                        }
                                        assert_eq!(r, 0, "internal error: not a multiple {ex:?}");
                                        if ex.len() >= 2 {
                                            found.lock().unwrap().insert(ex);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    for &i in &touched {
                        tab[i as usize] = 0;
                    }
                    touched.clear();
                    let d = done.fetch_add(1, Ordering::Relaxed) + 1;
                    if d % (nparts / 32).max(1) == 0 {
                        let el = tl.elapsed().as_secs_f64();
                        eprintln!("  {d}/{nparts} partitions, {:.0}s, eta {:.0}s", t0.elapsed().as_secs_f64(), el * (nparts - d) as f64 / d as f64);
                    }
                }
                probes.fetch_add(my_probes, Ordering::Relaxed);
                inserted.fetch_add(my_ins, Ordering::Relaxed);
                ncands.fetch_add(my_cands, Ordering::Relaxed);
            });
        }
    });
    let found = found.into_inner().unwrap();
    let secs = t0.elapsed().as_secs_f64();
    let probes = probes.load(Ordering::Relaxed);
    // every reported set is a multiple; keep the weight-w ones in range
    let mut by_w: std::collections::BTreeMap<usize, (usize, u32)> = Default::default();
    let mut best: Option<u32> = None;
    for ex in &found {
        let d = *ex.last().unwrap();
        let e = by_w.entry(ex.len()).or_insert((0, u32::MAX));
        e.0 += 1;
        e.1 = e.1.min(d);
        if ex.len() == w && (d as usize) >= lo && (d as usize) < n {
            best = Some(best.map_or(d, |b| b.min(d)));
        }
    }
    for ex in &found {
        let d = *ex.last().unwrap();
        if ex.len() < w || (ex.len() == w && Some(d) == best) {
            println!("HIT w={} D={} exps={}", ex.len(), d, ex.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
        }
    }
    for (wt, (c, d)) in &by_w {
        println!("FOUND weight={wt} count={c} min_degree={d}");
    }
    let rng = if lo <= w - 1 { format!("degree < {n}") } else { format!("degree in [{lo}, {n})") };
    let stats = format!(
        "secs={secs:.1} probes={probes} inserts={} candidates={} kbits={kbits} split={a1}+{a2}/{b1}+{b2}",
        inserted.load(Ordering::Relaxed),
        ncands.load(Ordering::Relaxed)
    );
    match best {
        Some(d) => println!("RESULT poly=0x{:x} width={width} w={w} N={n} L_w={d} (exact: every weight-{w} multiple of {rng} enumerated) {stats}", o.poly),
        None if lo <= w - 1 => println!("RESULT poly=0x{:x} width={width} w={w} N={n} L_w>={n} (none of degree < {n}) {stats}", o.poly),
        None => println!("RESULT poly=0x{:x} width={width} w={w} N={n} lo={lo} (none of degree in [{lo}, {n})) {stats}", o.poly),
    }
}

fn avx512_ok() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        is_x86_feature_detected!("avx512f") && is_x86_feature_detected!("avx512bw") && is_x86_feature_detected!("avx512vl") && is_x86_feature_detected!("avx512dq")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}
