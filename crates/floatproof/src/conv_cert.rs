//! Case-split certificate, SMT queries and exhaustive sweeps for the
//! compiler-builtins integer <-> float conversions ([`crate::conv`]).
//!
//! **Case split.** Each function's argument space is cut into classes, each a
//! cube (some argument bits fixed, the rest free):
//!
//! * integer -> float: the position `k` of the leading one of the magnitude
//!   (bits above `k` are 0, bit `k` is 1, bits below are free), plus zero; for
//!   signed arguments the cube is on the magnitude and the sign is fixed, and
//!   the argument is its two's complement;
//! * float -> integer: the sign and the exponent field, one class per exponent
//!   from `EXP_BIAS` to `EXP_BIAS + BITS(int)` (where the shifts depend on it),
//!   aligned blocks of exponents below and above (the result does not depend
//!   on the shift there), and the all-ones exponent (infinities and NaNs).
//!
//! Inside a class every shift amount of the transcription is a constant, so
//! the transcription runs over a vector of BDDs (one per bit, variables = the
//! free argument bits, most significant first) without approximation: every
//! `+`, `-`, comparison and branch is computed exactly. The specification is
//! built over the same variables from its definition (nearest float by
//! comparing the dropped tail with one half ulp, ties to even; truncation and
//! saturation by the exponent range), not from the model. Reduced ordered BDDs
//! are canonical, so model == specification is node identity, bit by bit.
//! The same run checks that no `<<`, `>>`, `+`, `-`, unary `-` or
//! `cast_from` overflows on any argument of the class (no debug-build panic).
//!
//! A class line records the cube, its number of free bits and the node count
//! of the shared result BDD, which is canonical for the variable order, so an
//! independent implementation (`tools/check_conv.py`) reprints the same bytes.
//! Coverage: the cubes of a function are disjoint and their sizes sum to
//! `2^BITS` (checked; for signed arguments per sign, against the magnitude
//! ranges `[0, 2^(B-1))` and `[1, 2^(B-1)]`).
//!
//! **SMT.** The same transcription, run over SMT-LIB bit-vector terms, gives
//! one query per function: result != `(_ to_fp ...) RNE x` (or Rust's
//! saturating `fp.to_ubv`/`fp.to_sbv` RTZ for float -> int) must be `unsat`,
//! and so must the disjunction of the overflow conditions.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt::Write;
use std::collections::HashMap;

use crate::bigint::Big;
use crate::conv::{self, Dir, Dom, FUNCS, FloatFmt, Func, Mutant, mask};

// ---------------------------------------------------------------------------
// Reduced ordered BDDs.

/// Node index: 0 = false, 1 = true.
pub type Node = u32;
pub const FALSE: Node = 0;
pub const TRUE: Node = 1;
const TERMINAL: u32 = u32::MAX;

#[derive(Default, Clone, Copy)]
struct FxBuild;
struct FxHasher(u64);
impl core::hash::Hasher for FxHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(b as u64);
        }
    }
    fn write_u32(&mut self, x: u32) {
        self.write_u64(x as u64);
    }
    fn write_u64(&mut self, x: u64) {
        self.0 = (self.0.rotate_left(5) ^ x).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
}
impl core::hash::BuildHasher for FxBuild {
    type Hasher = FxHasher;
    fn build_hasher(&self) -> FxHasher {
        FxHasher(0)
    }
}

/// A BDD manager. Variable `level` 0 is the root-most.
pub struct Bdd {
    var: Vec<u32>,
    lo: Vec<Node>,
    hi: Vec<Node>,
    unique: HashMap<(u32, Node, Node), Node, FxBuild>,
    memo: HashMap<(Node, Node, Node), Node, FxBuild>,
}

impl Default for Bdd {
    fn default() -> Self {
        Bdd::new()
    }
}

impl Bdd {
    pub fn new() -> Bdd {
        Bdd {
            var: vec![TERMINAL, TERMINAL],
            lo: vec![FALSE, TRUE],
            hi: vec![FALSE, TRUE],
            unique: HashMap::with_hasher(FxBuild),
            memo: HashMap::with_hasher(FxBuild),
        }
    }
    fn mk(&mut self, v: u32, lo: Node, hi: Node) -> Node {
        if lo == hi {
            return lo;
        }
        if let Some(&n) = self.unique.get(&(v, lo, hi)) {
            return n;
        }
        let n = self.var.len() as Node;
        self.var.push(v);
        self.lo.push(lo);
        self.hi.push(hi);
        self.unique.insert((v, lo, hi), n);
        n
    }
    /// The variable at `level`.
    pub fn var(&mut self, level: u32) -> Node {
        self.mk(level, FALSE, TRUE)
    }
    fn top(&self, n: Node) -> u32 {
        self.var[n as usize]
    }
    fn cof(&self, n: Node, v: u32) -> (Node, Node) {
        if self.var[n as usize] == v { (self.lo[n as usize], self.hi[n as usize]) } else { (n, n) }
    }
    pub fn ite(&mut self, f: Node, g: Node, h: Node) -> Node {
        if f == TRUE {
            return g;
        }
        if f == FALSE {
            return h;
        }
        if g == h {
            return g;
        }
        if g == TRUE && h == FALSE {
            return f;
        }
        if let Some(&r) = self.memo.get(&(f, g, h)) {
            return r;
        }
        let v = self.top(f).min(self.top(g)).min(self.top(h));
        let (f0, f1) = self.cof(f, v);
        let (g0, g1) = self.cof(g, v);
        let (h0, h1) = self.cof(h, v);
        let lo = self.ite(f0, g0, h0);
        let hi = self.ite(f1, g1, h1);
        let r = self.mk(v, lo, hi);
        self.memo.insert((f, g, h), r);
        r
    }
    pub fn not(&mut self, a: Node) -> Node {
        self.ite(a, FALSE, TRUE)
    }
    pub fn and(&mut self, a: Node, b: Node) -> Node {
        self.ite(a, b, FALSE)
    }
    pub fn or(&mut self, a: Node, b: Node) -> Node {
        self.ite(a, TRUE, b)
    }
    pub fn xor(&mut self, a: Node, b: Node) -> Node {
        let nb = self.not(b);
        self.ite(a, nb, b)
    }
    /// Distinct internal nodes reachable from `roots`.
    pub fn count(&self, roots: &[Node]) -> usize {
        let mut seen = std::collections::HashSet::with_hasher(FxBuild);
        let mut stack: Vec<Node> = roots.iter().copied().filter(|&n| n > TRUE).collect();
        while let Some(n) = stack.pop() {
            if seen.insert(n) {
                for c in [self.lo[n as usize], self.hi[n as usize]] {
                    if c > TRUE {
                        stack.push(c);
                    }
                }
            }
        }
        seen.len()
    }
    /// One assignment (level -> value) satisfying `n`, unset levels false.
    pub fn witness(&self, mut n: Node) -> Option<Vec<(u32, bool)>> {
        if n == FALSE {
            return None;
        }
        let mut out = Vec::new();
        while n != TRUE {
            let (lo, hi) = (self.lo[n as usize], self.hi[n as usize]);
            if lo != FALSE {
                out.push((self.var[n as usize], false));
                n = lo;
            } else {
                out.push((self.var[n as usize], true));
                n = hi;
            }
        }
        Some(out)
    }
}

// ---------------------------------------------------------------------------
// Bit-vector helpers over BDDs (LSB first).

pub type Bits = Vec<Node>;

fn konst(w: u32, v: u128) -> Bits {
    (0..w).map(|i| if (v >> i) & 1 == 1 { TRUE } else { FALSE }).collect()
}
fn concrete(a: &Bits) -> Option<u128> {
    let mut v = 0u128;
    for (i, &b) in a.iter().enumerate() {
        match b {
            TRUE => v |= 1u128 << i,
            FALSE => {}
            _ => return None,
        }
    }
    Some(v)
}
/// a + b + cin, and the carry out.
fn adder(m: &mut Bdd, a: &Bits, b: &Bits, mut c: Node) -> (Bits, Node) {
    let mut s = Vec::with_capacity(a.len());
    for i in 0..a.len() {
        let x = m.xor(a[i], b[i]);
        s.push(m.xor(x, c));
        let g = m.and(a[i], b[i]);
        let p = m.and(x, c);
        c = m.or(g, p);
    }
    (s, c)
}
fn bnot(m: &mut Bdd, a: &Bits) -> Bits {
    a.iter().map(|&x| m.not(x)).collect()
}
/// a - b and the borrow out.
fn subber(m: &mut Bdd, a: &Bits, b: &Bits) -> (Bits, Node) {
    let nb = bnot(m, b);
    let (s, c) = adder(m, a, &nb, TRUE);
    let borrow = m.not(c);
    (s, borrow)
}
fn beq(m: &mut Bdd, a: &Bits, b: &Bits) -> Node {
    let mut r = TRUE;
    for i in 0..a.len() {
        let x = m.xor(a[i], b[i]);
        let nx = m.not(x);
        r = m.and(r, nx);
    }
    r
}
fn bult(m: &mut Bdd, a: &Bits, b: &Bits) -> Node {
    // from the least significant bit up: lt = (!a & b) | (a == b) & lt
    let mut lt = FALSE;
    for i in 0..a.len() {
        let na = m.not(a[i]);
        let g = m.and(na, b[i]);
        let x = m.xor(a[i], b[i]);
        let eq = m.not(x);
        let keep = m.and(eq, lt);
        lt = m.or(g, keep);
    }
    lt
}
fn bite(m: &mut Bdd, c: Node, a: &Bits, b: &Bits) -> Bits {
    (0..a.len()).map(|i| m.ite(c, a[i], b[i])).collect()
}

// ---------------------------------------------------------------------------
// The symbolic domain.

/// Runs the transcription on one class. `faults` collects overflows that some
/// argument of the class reaches, and shifts whose amount is not constant on
/// the class (which would mean the class is too coarse).
pub struct Sym<'a> {
    pub m: &'a mut Bdd,
    pc: Node,
    pub faults: Vec<String>,
}

impl<'a> Sym<'a> {
    pub fn new(m: &'a mut Bdd) -> Sym<'a> {
        Sym { m, pc: TRUE, faults: Vec::new() }
    }
    fn check(&mut self, bad: Node, what: &str) {
        let hit = self.m.and(self.pc, bad);
        if hit != FALSE {
            self.faults.push(String::from(what));
        }
    }
    fn amount(&mut self, a: &Bits, b: &Bits, checked: bool) -> u32 {
        match concrete(b) {
            Some(k) => {
                if checked && k >= a.len() as u128 && self.pc != FALSE {
                    self.faults.push(String::from("shift overflow"));
                }
                (k % a.len() as u128) as u32
            }
            None => {
                self.faults.push(String::from("shift amount not constant on the class"));
                0
            }
        }
    }
}

fn shl_bits(a: &Bits, k: u32) -> Bits {
    let w = a.len();
    (0..w).map(|i| if i >= k as usize { a[i - k as usize] } else { FALSE }).collect()
}
fn shr_bits(a: &Bits, k: u32, fill: Node) -> Bits {
    let w = a.len();
    (0..w).map(|i| if i + (k as usize) < w { a[i + k as usize] } else { fill }).collect()
}

impl Dom for Sym<'_> {
    type V = Bits;
    fn lit(&mut self, w: u32, v: u128) -> Bits {
        konst(w, v)
    }
    fn width(&self, a: &Bits) -> u32 {
        a.len() as u32
    }
    fn shl(&mut self, a: &Bits, b: &Bits) -> Bits {
        let k = self.amount(a, b, true);
        shl_bits(a, k)
    }
    fn wrapping_shl(&mut self, a: &Bits, b: &Bits) -> Bits {
        let k = self.amount(a, b, false);
        shl_bits(a, k)
    }
    fn shr(&mut self, a: &Bits, b: &Bits) -> Bits {
        let k = self.amount(a, b, true);
        shr_bits(a, k, FALSE)
    }
    fn sar(&mut self, a: &Bits, b: &Bits) -> Bits {
        let k = self.amount(a, b, true);
        let top = *a.last().unwrap();
        shr_bits(a, k, top)
    }
    fn and(&mut self, a: &Bits, b: &Bits) -> Bits {
        (0..a.len()).map(|i| self.m.and(a[i], b[i])).collect()
    }
    fn or(&mut self, a: &Bits, b: &Bits) -> Bits {
        (0..a.len()).map(|i| self.m.or(a[i], b[i])).collect()
    }
    fn not(&mut self, a: &Bits) -> Bits {
        bnot(self.m, a)
    }
    fn add(&mut self, a: &Bits, b: &Bits) -> Bits {
        let (s, c) = adder(self.m, a, b, FALSE);
        self.check(c, "add overflow");
        s
    }
    fn sub(&mut self, a: &Bits, b: &Bits) -> Bits {
        let (s, borrow) = subber(self.m, a, b);
        self.check(borrow, "sub overflow");
        s
    }
    fn neg(&mut self, a: &Bits) -> Bits {
        let min = konst(a.len() as u32, 1u128 << (a.len() - 1));
        let is_min = beq(self.m, a, &min);
        self.check(is_min, "neg overflow");
        self.wrapping_neg(a)
    }
    fn wrapping_neg(&mut self, a: &Bits) -> Bits {
        let z = konst(a.len() as u32, 0);
        subber(self.m, &z, a).0
    }
    fn cast(&mut self, a: &Bits, w: u32) -> Bits {
        (0..w as usize).map(|i| if i < a.len() { a[i] } else { FALSE }).collect()
    }
    fn cast_signed(&mut self, a: &Bits, w: u32) -> Bits {
        let top = *a.last().unwrap();
        (0..w as usize).map(|i| if i < a.len() { a[i] } else { top }).collect()
    }
    fn cast_checked(&mut self, a: &Bits, w: u32) -> Bits {
        let mut lost = FALSE;
        for i in w as usize..a.len() {
            lost = self.m.or(lost, a[i]);
        }
        self.check(lost, "cast_from loses bits");
        self.cast(a, w)
    }
    fn clz(&mut self, a: &Bits) -> Bits {
        let w = a.len() as u32;
        let mut r = konst(32, w as u128);
        for i in 0..w {
            let k = konst(32, (w - 1 - i) as u128);
            r = bite(self.m, a[i as usize], &k, &r);
        }
        r
    }
    fn eq(&mut self, a: &Bits, b: &Bits) -> Bits {
        vec![beq(self.m, a, b)]
    }
    fn ne(&mut self, a: &Bits, b: &Bits) -> Bits {
        let e = beq(self.m, a, b);
        vec![self.m.not(e)]
    }
    fn ult(&mut self, a: &Bits, b: &Bits) -> Bits {
        vec![bult(self.m, a, b)]
    }
    fn ule(&mut self, a: &Bits, b: &Bits) -> Bits {
        let gt = bult(self.m, b, a);
        vec![self.m.not(gt)]
    }
    fn branch(&mut self, c: &Bits, t: impl FnOnce(&mut Self) -> Bits, e: impl FnOnce(&mut Self) -> Bits) -> Bits {
        let c = c[0];
        let saved = self.pc;
        let pt = self.m.and(saved, c);
        let nc = self.m.not(c);
        let pe = self.m.and(saved, nc);
        if pt == FALSE {
            return e(self);
        }
        if pe == FALSE {
            return t(self);
        }
        self.pc = pt;
        let tv = t(self);
        self.pc = pe;
        let ev = e(self);
        self.pc = saved;
        bite(self.m, c, &tv, &ev)
    }
}

// ---------------------------------------------------------------------------
// Classes.

/// One cube of a function's argument space.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Class {
    /// int -> float: the argument (or, signed, the magnitude) is 0.
    Zero,
    /// int -> float: sign, and the magnitude's leading one at bit `k`.
    Lead { neg: bool, k: u32 },
    /// int -> float, signed: the magnitude is 2^(B-1) (the argument is MIN).
    Min,
    /// float -> int: sign and exponent fields in `[lo, lo + 2^free)`.
    Exp { neg: bool, lo: u32, free: u32 },
}

impl Class {
    /// Text form used in the certificate.
    pub fn label(&self) -> String {
        match self {
            Class::Zero => String::from("zero"),
            Class::Lead { neg, k } => format!("{}k={k}", if *neg { '-' } else { '+' }),
            Class::Min => String::from("-min"),
            Class::Exp { neg, lo, free } => {
                let s = if *neg { '-' } else { '+' };
                if *free == 0 { format!("{s}E={lo}") } else { format!("{s}E={lo}..{}", lo + (1 << free) - 1) }
            }
        }
    }
}

/// Aligned blocks covering `[lo, hi]` (inclusive), as `(start, free bits)`.
pub fn blocks(mut lo: u32, hi: u32) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    while lo <= hi {
        let mut j = 0;
        while j < 31 && lo % (1 << (j + 1)) == 0 && lo as u64 + (1u64 << (j + 1)) - 1 <= hi as u64 {
            j += 1;
        }
        out.push((lo, j));
        lo += 1 << j;
        if lo == 0 {
            break;
        }
    }
    out
}

/// The classes of `func`, in certificate order.
pub fn classes(func: &Func) -> Vec<Class> {
    let b = func.int.bits;
    let mut out = Vec::new();
    match func.dir {
        Dir::IntToFloat => {
            out.push(Class::Zero);
            let top = if func.int.signed { b - 1 } else { b };
            for k in 0..top {
                out.push(Class::Lead { neg: false, k });
            }
            if func.int.signed {
                for k in 0..top {
                    out.push(Class::Lead { neg: true, k });
                }
                out.push(Class::Min);
            }
        }
        Dir::FloatToInt => {
            let f = func.float;
            let sat = f.exp_sat();
            let first = f.bias();
            let last = (f.bias() + b).min(sat - 1);
            for neg in [false, true] {
                for (lo, free) in blocks(0, first - 1) {
                    out.push(Class::Exp { neg, lo, free });
                }
                for e in first..=last {
                    out.push(Class::Exp { neg, lo: e, free: 0 });
                }
                if last + 1 <= sat - 1 {
                    for (lo, free) in blocks(last + 1, sat - 1) {
                        out.push(Class::Exp { neg, lo, free });
                    }
                }
                out.push(Class::Exp { neg, lo: sat, free: 0 });
            }
        }
    }
    out
}

/// Number of free argument bits of a class.
pub fn free_bits(func: &Func, c: &Class) -> u32 {
    match c {
        Class::Zero | Class::Min => 0,
        Class::Lead { k, .. } => *k,
        Class::Exp { free, .. } => free + func.float.sig,
    }
}

/// BDD level of argument (or magnitude) bit `j` of a `w`-bit word.
fn level(w: u32, j: u32) -> u32 {
    w - 1 - j
}

/// The class's argument as a bit vector, plus (int -> float) the magnitude.
fn class_input(m: &mut Bdd, func: &Func, c: &Class) -> (Bits, Bits) {
    let w = func.in_bits();
    match c {
        Class::Zero => (konst(w, 0), konst(w, 0)),
        Class::Min => {
            let a = konst(w, 1u128 << (w - 1));
            (a.clone(), a)
        }
        Class::Lead { neg, k } => {
            let a: Bits = (0..w)
                .map(|j| {
                    if j > *k {
                        FALSE
                    } else if j == *k {
                        TRUE
                    } else {
                        m.var(level(w, j))
                    }
                })
                .collect();
            let x = if *neg {
                let z = konst(w, 0);
                subber(m, &z, &a).0
            } else {
                a.clone()
            };
            (x, a)
        }
        Class::Exp { neg, lo, free } => {
            let f = func.float;
            let mut x = Vec::with_capacity(w as usize);
            for j in 0..w {
                let bit = if j < f.sig {
                    m.var(level(w, j))
                } else if j < w - 1 {
                    let ej = j - f.sig;
                    if ej < *free {
                        m.var(level(w, j))
                    } else if (lo >> ej) & 1 == 1 {
                        TRUE
                    } else {
                        FALSE
                    }
                } else if *neg {
                    TRUE
                } else {
                    FALSE
                };
                x.push(bit);
            }
            (x, Vec::new())
        }
    }
}

/// Encodes biased exponent `e` with fraction field `frac` (SIG_BITS wide), or
/// +infinity when `e` reaches the all-ones exponent.
fn encode(f: FloatFmt, e: u32, frac: &Bits) -> Bits {
    if e >= f.exp_sat() {
        return konst(f.bits, f.exp_mask());
    }
    let mut out = frac.clone();
    out.extend(konst(f.bits - f.sig, e as u128));
    out
}

/// Nearest float to the magnitude `a` (whose leading one is at `k`), ties to
/// even, from the definition: keep the top `p` bits `H`, compare the dropped
/// tail `T` with half an ulp `2^(d-1)`, round up when `T > half` or `T == half`
/// and `H` is odd; a carry out of `H` moves to the next binade (or infinity).
fn spec_round(m: &mut Bdd, a: &Bits, k: Option<u32>, f: FloatFmt) -> (Bits, String) {
    let Some(k) = k else {
        return (konst(f.bits, 0), String::from("exact"));
    };
    let p = f.sig + 1;
    let e = f.bias() + k;
    if k < p {
        // exact: fraction bit j holds a[j - (p-1-k)]
        let s = p - 1 - k;
        let frac: Bits = (0..f.sig).map(|j| if j >= s { a[(j - s) as usize] } else { FALSE }).collect();
        return (encode(f, e, &frac), format!("exact e={e}"));
    }
    let d = k - (p - 1);
    let h: Bits = a[d as usize..=k as usize].to_vec();
    let tail: Bits = a[..d as usize].to_vec();
    let half = konst(d, 1u128 << (d - 1));
    let gt = bult(m, &half, &tail);
    let eq = beq(m, &tail, &half);
    let tie_odd = m.and(eq, h[0]);
    let up = m.or(gt, tie_odd);
    let mut upv = konst(p, 0);
    upv[0] = up;
    let (hn, carry) = adder(m, &h, &upv, FALSE);
    let normal = encode(f, e, &hn[..f.sig as usize].to_vec());
    let bumped = encode(f, e + 1, &konst(f.sig, 0));
    (bite(m, carry, &bumped, &normal), format!("round e={e} drop={d}"))
}

/// float -> int specification on a class, from the definition.
fn spec_f2i(m: &mut Bdd, func: &Func, c: &Class, x: &Bits) -> (Bits, String) {
    let f = func.float;
    let it = func.int;
    let b = it.bits;
    let Class::Exp { neg, lo, free } = *c else { unreachable!() };
    let hi = lo + (1 << free) - 1;
    let sat_hi = it.max();
    let sat_lo = it.min();
    let frac: Bits = x[..f.sig as usize].to_vec();
    if lo == f.exp_sat() {
        // infinities saturate, NaNs give 0
        let z = konst(f.sig, 0);
        let is_inf = beq(m, &frac, &z);
        let sat = konst(b, if neg { sat_lo } else { sat_hi });
        return (bite(m, is_inf, &sat, &konst(b, 0)), String::from("inf/nan"));
    }
    // |value| lies in [2^(E-bias), 2^(E-bias+1)) for E >= 1 and below 1 for E = 0.
    let unsigned_neg = !it.signed && neg;
    if hi < f.bias() || unsigned_neg {
        if hi >= f.bias() || lo < f.bias() && unsigned_neg {
            // unsigned, negative: (-1, 0] truncates to 0 and <= -1 saturates to 0
        }
        return (konst(b, 0), String::from(if unsigned_neg { "negative" } else { "below 1" }));
    }
    let limit = f.bias() + if it.signed { b - 1 } else { b }; // |value| >= 2^(limit-bias) saturates
    if lo >= limit {
        return (konst(b, if neg { sat_lo } else { sat_hi }), String::from("saturates"));
    }
    assert!(free == 0 && lo >= f.bias(), "class straddles a boundary");
    // in range: trunc(|value|) = (2^sig + frac) * 2^(E - bias - sig), truncated
    let mut sig = frac.clone();
    sig.push(TRUE);
    let sh = lo as i64 - f.bias() as i64 - f.sig as i64;
    let mag: Bits = (0..b as i64)
        .map(|j| {
            let src = j - sh;
            if src >= 0 && src < sig.len() as i64 { sig[src as usize] } else { FALSE }
        })
        .collect();
    if neg {
        let z = konst(b, 0);
        (subber(m, &z, &mag).0, format!("trunc shift={sh}"))
    } else {
        (mag, format!("trunc shift={sh}"))
    }
}

/// Result of checking one class.
pub struct ClassResult {
    pub line: String,
    pub ok: bool,
    pub failure: Option<String>,
}

fn assemble(func: &Func, c: &Class, assign: &[(u32, bool)]) -> u128 {
    let w = func.in_bits();
    let mut free = 0u128;
    for &(lvl, v) in assign {
        if v {
            free |= 1u128 << (w - 1 - lvl);
        }
    }
    match c {
        Class::Zero => 0,
        Class::Min => 1u128 << (w - 1),
        Class::Lead { neg, k } => {
            let a = (1u128 << k) | (free & mask(*k));
            if *neg { a.wrapping_neg() & mask(w) } else { a }
        }
        Class::Exp { neg, lo, free: fe } => {
            let f = func.float;
            let e_mask = (mask(*fe) as u128) << f.sig;
            let e = ((*lo as u128) << f.sig) & !e_mask;
            let s = if *neg { 1u128 << (w - 1) } else { 0 };
            s | e | (free & (e_mask | f.sig_mask()))
        }
    }
}

/// Runs the transcription and the specification on one class.
pub fn check_class(func: &Func, c: &Class, mu: Mutant) -> ClassResult {
    let mut m = Bdd::new();
    let (x, a) = class_input(&mut m, func, c);
    let (spec, fact) = match func.dir {
        Dir::IntToFloat => {
            let k = match c {
                Class::Zero => None,
                Class::Lead { k, .. } => Some(*k),
                Class::Min => Some(func.int.bits - 1),
                _ => unreachable!(),
            };
            let (mut s, fact) = spec_round(&mut m, &a, k, func.float);
            let neg = matches!(c, Class::Lead { neg: true, .. } | Class::Min);
            if neg {
                *s.last_mut().unwrap() = TRUE;
            }
            (s, fact)
        }
        Dir::FloatToInt => spec_f2i(&mut m, func, c, &x),
    };
    let (out, faults) = {
        let mut d = Sym::new(&mut m);
        let out = conv::model(&mut d, func, &x, mu);
        (out, d.faults)
    };
    let label = c.label();
    let free = free_bits(func, c);
    let mut failure = None;
    if let Some(fl) = faults.first() {
        failure = Some(format!("{} {label}: {fl}", func.name()));
    } else if out != spec {
        let i = (0..out.len()).find(|&i| out[i] != spec[i]).unwrap();
        let diff = m.xor(out[i], spec[i]);
        let wit = m.witness(diff).unwrap();
        let xin = assemble(func, c, &wit);
        let (got, _) = conv::run(func, xin, mu);
        let want = conv::reference::eval(func, xin);
        failure = Some(format!("{} {label}: result bit {i} differs, e.g. argument {xin:#x}: model {got:#x}, specification {want:#x}", func.name()));
    }
    let nodes = m.count(&out);
    let line = format!("C {} {label} free={free} nodes={nodes} {fact}\n", func.name());
    ClassResult { line, ok: failure.is_none(), failure }
}

/// Checks that the classes of `func` partition its argument space: cube sizes
/// sum to the space and the union is everything (so they are disjoint).
pub fn coverage(func: &Func, cls: &[Class]) -> Result<(), String> {
    let w = func.in_bits();
    let mut m = Bdd::new();
    match func.dir {
        Dir::IntToFloat => {
            // per sign, over the magnitude bits
            for neg in [false, true] {
                if neg && !func.int.signed {
                    continue;
                }
                let mut size = Big::zero();
                let mut union = FALSE;
                for c in cls {
                    let is_neg = matches!(c, Class::Lead { neg: true, .. } | Class::Min);
                    if is_neg != neg {
                        continue;
                    }
                    let (_, a) = class_input(&mut m, func, c);
                    // the cube as a predicate over the magnitude variables
                    let mut cube = TRUE;
                    for (j, &bit) in a.iter().enumerate() {
                        let v = m.var(level(w, j as u32));
                        let lit = match bit {
                            TRUE => v,
                            FALSE => m.not(v),
                            _ => TRUE,
                        };
                        cube = m.and(cube, lit);
                    }
                    let inter = m.and(union, cube);
                    if inter != FALSE {
                        return Err(format!("{}: {} overlaps an earlier class", func.name(), c.label()));
                    }
                    union = m.or(union, cube);
                    size = size.add(&Big::pow2(free_bits(func, c)));
                }
                // target set of magnitudes
                let vars: Bits = (0..w).map(|j| m.var(level(w, j))).collect();
                let (target, want) = if !func.int.signed {
                    (TRUE, Big::pow2(w))
                } else if !neg {
                    let lim = konst(w, 1u128 << (w - 1));
                    (bult(&mut m, &vars, &lim), Big::pow2(w - 1))
                } else {
                    let z = konst(w, 0);
                    let lim = konst(w, 1u128 << (w - 1));
                    let gt0 = bult(&mut m, &z, &vars);
                    let gtl = bult(&mut m, &lim, &vars);
                    let le = m.not(gtl);
                    (m.and(gt0, le), Big::pow2(w - 1))
                };
                if union != target || size.cmp(&want) != core::cmp::Ordering::Equal {
                    return Err(format!("{}: classes do not cover the {} arguments", func.name(), if neg { "negative" } else { "non-negative" }));
                }
            }
        }
        Dir::FloatToInt => {
            let mut size = Big::zero();
            let mut union = FALSE;
            for c in cls {
                let (x, _) = class_input(&mut m, func, c);
                let mut cube = TRUE;
                for (j, &bit) in x.iter().enumerate() {
                    let v = m.var(level(w, j as u32));
                    let lit = match bit {
                        TRUE => v,
                        FALSE => m.not(v),
                        _ => TRUE,
                    };
                    cube = m.and(cube, lit);
                }
                let inter = m.and(union, cube);
                if inter != FALSE {
                    return Err(format!("{}: {} overlaps an earlier class", func.name(), c.label()));
                }
                union = m.or(union, cube);
                size = size.add(&Big::pow2(free_bits(func, c)));
            }
            if union != TRUE || size.cmp(&Big::pow2(w)) != core::cmp::Ordering::Equal {
                return Err(format!("{}: classes do not cover every bit pattern", func.name()));
            }
        }
    }
    Ok(())
}

/// Certificate text of one function and its failures.
pub fn derive_func(func: &Func, mu: Mutant, stop_at_first: bool) -> (String, Vec<String>) {
    let cls = classes(func);
    let mut text = String::new();
    let mut fails = Vec::new();
    if let Err(e) = coverage(func, &cls) {
        fails.push(e);
    }
    let mut total_nodes = 0usize;
    for c in &cls {
        let r = check_class(func, c, mu);
        text.push_str(&r.line);
        total_nodes += r.line.split(" nodes=").nth(1).and_then(|s| s.split(' ').next()).and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);
        if let Some(f) = r.failure {
            fails.push(f);
            if stop_at_first {
                break;
            }
        }
    }
    let _ = writeln!(
        text,
        "F {} {} classes={} arguments=2^{} nodes={} {}",
        func.name(),
        func.symbol,
        cls.len(),
        func.in_bits(),
        total_nodes,
        if fails.is_empty() { "proved" } else { "FAILED" }
    );
    (text, fails)
}

/// The whole certificate (all 36 functions), computed on `threads` workers.
pub fn derive_all(threads: usize) -> (String, Vec<String>) {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let slots: Vec<std::sync::Mutex<Option<(String, Vec<String>)>>> = FUNCS.iter().map(|_| std::sync::Mutex::new(None)).collect();
    // largest first
    let mut order: Vec<usize> = (0..FUNCS.len()).collect();
    order.sort_by_key(|&i| core::cmp::Reverse(classes(&FUNCS[i]).len() as u64 * FUNCS[i].in_bits() as u64));
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| {
                loop {
                    let j = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if j >= order.len() {
                        break;
                    }
                    let i = order[j];
                    let r = derive_func(&FUNCS[i], Mutant::None, false);
                    *slots[i].lock().unwrap() = Some(r);
                }
            });
        }
    });
    let mut text = String::from(
        "# floatproof certificate v1: compiler_builtins 0.1.160 src/float/conv.rs, every integer <-> float\n\
         # conversion over every argument (case split + BDDs; PROOF.md section 11). Derived by\n\
         # `floatproof conv-cert gen`, re-derived by `floatproof conv-cert check` and independently by\n\
         # tools/check_conv.py. Lines:\n\
         #   C func class free=<free argument bits> nodes=<shared result BDD nodes> <specification case>\n\
         #   F func symbol classes=<n> arguments=2^<bits> nodes=<sum> proved\n",
    );
    let mut fails = Vec::new();
    let mut classes_total = 0usize;
    for (i, s) in slots.iter().enumerate() {
        let (t, f) = s.lock().unwrap().take().unwrap();
        text.push_str(&t);
        fails.extend(f);
        classes_total += classes(&FUNCS[i]).len();
    }
    let _ = writeln!(text, "T functions={} classes={classes_total} failures={}", FUNCS.len(), fails.len());
    (text, fails)
}

// ---------------------------------------------------------------------------
// SMT-LIB generation.

/// Runs the transcription over SMT-LIB terms.
pub struct Smt {
    defs: String,
    n: usize,
    pc: String,
    pub obligations: Vec<String>,
}

/// An SMT term: width and expression (a name or a literal).
#[derive(Clone, Debug)]
pub struct Term {
    pub w: u32,
    pub e: String,
}

fn bv(w: u32, v: u128) -> String {
    let v = v & mask(w);
    if w % 4 == 0 { format!("#x{:0width$x}", v, width = (w / 4) as usize) } else { format!("#b{:0width$b}", v, width = w as usize) }
}

impl Smt {
    pub fn new() -> Smt {
        Smt { defs: String::new(), n: 0, pc: String::from("true"), obligations: Vec::new() }
    }
    fn def(&mut self, w: u32, e: String) -> Term {
        let name = format!("t{}", self.n);
        self.n += 1;
        let _ = writeln!(self.defs, "(define-fun {name} () (_ BitVec {w}) {e})");
        Term { w, e: name }
    }
    fn oblige(&mut self, bad: String, what: &str) {
        self.obligations.push(format!("(and {} {bad}) ; {what}", self.pc));
    }
    fn amount(&mut self, a: &Term, b: &Term) -> String {
        // the amount (32 bits) brought to the value's width
        if a.w > 32 { format!("((_ zero_extend {}) {})", a.w - 32, b.e) } else { b.e.clone() }
    }
    fn boolbv(&mut self, cond: String) -> Term {
        self.def(1, format!("(ite {cond} #b1 #b0)"))
    }
    pub fn defs(&self) -> &str {
        &self.defs
    }
    pub fn pc(&self) -> &str {
        &self.pc
    }
}

impl Default for Smt {
    fn default() -> Self {
        Smt::new()
    }
}

impl Dom for Smt {
    type V = Term;
    fn lit(&mut self, w: u32, v: u128) -> Term {
        Term { w, e: bv(w, v) }
    }
    fn width(&self, a: &Term) -> u32 {
        a.w
    }
    fn shl(&mut self, a: &Term, b: &Term) -> Term {
        self.oblige(format!("(bvuge {} {})", b.e, bv(32, a.w as u128)), "shift overflow");
        let k = self.amount(a, b);
        self.def(a.w, format!("(bvshl {} {k})", a.e))
    }
    fn wrapping_shl(&mut self, a: &Term, b: &Term) -> Term {
        let k = format!("(bvand {} {})", b.e, bv(32, (a.w - 1) as u128));
        let k = if a.w > 32 { format!("((_ zero_extend {}) {k})", a.w - 32) } else { k };
        self.def(a.w, format!("(bvshl {} {k})", a.e))
    }
    fn shr(&mut self, a: &Term, b: &Term) -> Term {
        self.oblige(format!("(bvuge {} {})", b.e, bv(32, a.w as u128)), "shift overflow");
        let k = self.amount(a, b);
        self.def(a.w, format!("(bvlshr {} {k})", a.e))
    }
    fn sar(&mut self, a: &Term, b: &Term) -> Term {
        self.oblige(format!("(bvuge {} {})", b.e, bv(32, a.w as u128)), "shift overflow");
        let k = self.amount(a, b);
        self.def(a.w, format!("(bvashr {} {k})", a.e))
    }
    fn and(&mut self, a: &Term, b: &Term) -> Term {
        self.def(a.w, format!("(bvand {} {})", a.e, b.e))
    }
    fn or(&mut self, a: &Term, b: &Term) -> Term {
        self.def(a.w, format!("(bvor {} {})", a.e, b.e))
    }
    fn not(&mut self, a: &Term) -> Term {
        self.def(a.w, format!("(bvnot {})", a.e))
    }
    fn add(&mut self, a: &Term, b: &Term) -> Term {
        let s = self.def(a.w, format!("(bvadd {} {})", a.e, b.e));
        self.oblige(format!("(bvult {} {})", s.e, a.e), "add overflow");
        s
    }
    fn sub(&mut self, a: &Term, b: &Term) -> Term {
        self.oblige(format!("(bvult {} {})", a.e, b.e), "sub overflow");
        self.def(a.w, format!("(bvsub {} {})", a.e, b.e))
    }
    fn neg(&mut self, a: &Term) -> Term {
        self.oblige(format!("(= {} {})", a.e, bv(a.w, 1u128 << (a.w - 1))), "neg overflow");
        self.def(a.w, format!("(bvneg {})", a.e))
    }
    fn wrapping_neg(&mut self, a: &Term) -> Term {
        self.def(a.w, format!("(bvneg {})", a.e))
    }
    fn cast(&mut self, a: &Term, w: u32) -> Term {
        match w.cmp(&a.w) {
            core::cmp::Ordering::Equal => a.clone(),
            core::cmp::Ordering::Less => self.def(w, format!("((_ extract {} 0) {})", w - 1, a.e)),
            core::cmp::Ordering::Greater => self.def(w, format!("((_ zero_extend {}) {})", w - a.w, a.e)),
        }
    }
    fn cast_signed(&mut self, a: &Term, w: u32) -> Term {
        match w.cmp(&a.w) {
            core::cmp::Ordering::Equal => a.clone(),
            core::cmp::Ordering::Less => self.def(w, format!("((_ extract {} 0) {})", w - 1, a.e)),
            core::cmp::Ordering::Greater => self.def(w, format!("((_ sign_extend {}) {})", w - a.w, a.e)),
        }
    }
    fn cast_checked(&mut self, a: &Term, w: u32) -> Term {
        if w < a.w {
            self.oblige(format!("(not (= ((_ extract {} {w}) {}) {}))", a.w - 1, a.e, bv(a.w - w, 0)), "cast_from loses bits");
        }
        self.cast(a, w)
    }
    fn clz(&mut self, a: &Term) -> Term {
        let mut e = bv(32, a.w as u128);
        for i in 0..a.w {
            e = format!("(ite (= ((_ extract {i} {i}) {}) #b1) {} {e})", a.e, bv(32, (a.w - 1 - i) as u128));
            if i % 8 == 7 {
                let t = self.def(32, e);
                e = t.e;
            }
        }
        self.def(32, e)
    }
    fn eq(&mut self, a: &Term, b: &Term) -> Term {
        self.boolbv(format!("(= {} {})", a.e, b.e))
    }
    fn ne(&mut self, a: &Term, b: &Term) -> Term {
        self.boolbv(format!("(not (= {} {}))", a.e, b.e))
    }
    fn ult(&mut self, a: &Term, b: &Term) -> Term {
        self.boolbv(format!("(bvult {} {})", a.e, b.e))
    }
    fn ule(&mut self, a: &Term, b: &Term) -> Term {
        self.boolbv(format!("(bvule {} {})", a.e, b.e))
    }
    fn branch(&mut self, c: &Term, t: impl FnOnce(&mut Self) -> Term, e: impl FnOnce(&mut Self) -> Term) -> Term {
        let cond = format!("(= {} #b1)", c.e);
        let saved = self.pc.clone();
        self.pc = format!("(and {saved} {cond})");
        let tv = t(self);
        self.pc = format!("(and {saved} (not {cond}))");
        let ev = e(self);
        self.pc = saved;
        self.def(tv.w, format!("(ite {cond} {} {})", tv.e, ev.e))
    }
}

/// SMT-LIB float sort of `f`.
fn fp_sort(f: FloatFmt) -> String {
    format!("(_ FloatingPoint {} {})", f.exp_bits(), f.sig + 1)
}

/// The SMT-LIB query for `func`: two `check-sat`s, both expected `unsat`:
/// the result differs from the SMT-LIB floating-point semantics, and some
/// operation overflows.
pub fn smt_query(func: &Func, mu: Mutant) -> String {
    let mut d = Smt::new();
    let w = func.in_bits();
    let x = Term { w, e: String::from("x") };
    let out = conv::model(&mut d, func, &x, mu);
    let f = func.float;
    let (eb, sb) = (f.exp_bits(), f.sig + 1);
    let mut s = String::new();
    let _ = writeln!(
        s,
        "; floatproof: compiler_builtins 0.1.160 {} ({}), generated by `floatproof conv-cert smt` from\n\
         ; the transcription in crates/floatproof/src/conv.rs{}. Both check-sat are expected unsat:\n\
         ; 1. the result differs from the SMT-LIB floating-point specification;\n\
         ; 2. some <<, >>, +, -, unary - or cast_from overflows (a debug build would panic).",
        func.symbol,
        func.name(),
        if mu == Mutant::None { String::new() } else { format!(" with mutant {mu:?}") }
    );
    let _ = writeln!(s, "(set-logic QF_FPBV)");
    let _ = writeln!(s, "(declare-const x (_ BitVec {w}))");
    s.push_str(d.defs());
    let _ = writeln!(s, "(define-fun out () (_ BitVec {}) {})", out.w, out.e);
    match func.dir {
        Dir::IntToFloat => {
            let conv = if func.int.signed { format!("(_ to_fp {eb} {sb})") } else { format!("(_ to_fp_unsigned {eb} {sb})") };
            let _ = writeln!(s, "(define-fun spec () {} ({conv} RNE x))", fp_sort(f));
            let _ = writeln!(s, "(push 1)\n(assert (not (= ((_ to_fp {eb} {sb}) out) spec)))\n(check-sat)\n(pop 1)");
        }
        Dir::FloatToInt => {
            let it = func.int;
            let b = it.bits;
            let _ = writeln!(s, "(define-fun v () {} ((_ to_fp {eb} {sb}) x))", fp_sort(f));
            // Rust `as`: NaN -> 0; below MIN -> MIN; at or above MAX + 1 -> MAX; otherwise RTZ.
            let pow = |k: u32| -> String {
                // 2^k as a value of the float format, or None when it overflows to infinity
                let e = f.bias() + k;
                if e >= f.exp_sat() {
                    String::from("(_ +oo {eb} {sb})").replace("{eb}", &eb.to_string()).replace("{sb}", &sb.to_string())
                } else {
                    format!("((_ to_fp {eb} {sb}) {})", bv(f.bits, (e as u128) << f.sig))
                }
            };
            let (lo_cond, hi_cond, conv) = if it.signed {
                (format!("(fp.lt v (fp.neg {}))", pow(b - 1)), format!("(fp.geq v {})", pow(b - 1)), format!("((_ fp.to_sbv {b}) RTZ v)"))
            } else {
                let one = format!("((_ to_fp {eb} {sb}) {})", bv(f.bits, f.one_bits()));
                (format!("(fp.leq v (fp.neg {one}))"), format!("(fp.geq v {})", pow(b)), format!("((_ fp.to_ubv {b}) RTZ v)"))
            };
            let _ = writeln!(
                s,
                "(define-fun spec () (_ BitVec {b}) (ite (fp.isNaN v) {} (ite {lo_cond} {} (ite {hi_cond} {} {conv}))))",
                bv(b, 0),
                bv(b, it.min()),
                bv(b, it.max())
            );
            let _ = writeln!(s, "(push 1)\n(assert (not (= out spec)))\n(check-sat)\n(pop 1)");
        }
    }
    if d.obligations.is_empty() {
        let _ = writeln!(s, "(push 1)\n(assert false)\n(check-sat)\n(pop 1)");
    } else {
        let _ = writeln!(s, "(push 1)\n(assert (or");
        for o in &d.obligations {
            let _ = writeln!(s, "  {o}");
        }
        let _ = writeln!(s, "))\n(check-sat)\n(pop 1)");
    }
    s
}

/// File name of a function's query.
pub fn smt_file(func: &Func) -> String {
    format!("{}.smt2", func.symbol.trim_start_matches('_'))
}

// ---------------------------------------------------------------------------
// Boundary values (for the differential harness).

/// Arguments at the edges of every class: each class's least and greatest
/// member, and for rounding classes every combination of (significand low
/// bit, round bit, sticky) at both ends of the significand range.
pub fn boundary_values(func: &Func) -> Vec<u128> {
    let w = func.in_bits();
    let mut out = Vec::new();
    for c in classes(func) {
        match c {
            Class::Zero => out.push(0),
            Class::Min => out.push(1u128 << (w - 1)),
            Class::Lead { neg, k } => {
                let mut mags = vec![1u128 << k, (1u128 << k) | mask(k)];
                let p = func.float.sig + 1;
                if k >= p {
                    let d = k - (p - 1);
                    let half = 1u128 << (d - 1);
                    let tails = [0, 1, half - 1, half, half + 1, mask(d)];
                    let hs = [1u128 << (p - 1), (1u128 << (p - 1)) + 1, (1u128 << p) - 2, (1u128 << p) - 1];
                    for h in hs {
                        for t in tails {
                            mags.push((h << d) | (t & mask(d)));
                        }
                    }
                }
                for a in mags {
                    out.push(if neg { a.wrapping_neg() & mask(w) } else { a });
                }
            }
            Class::Exp { neg, lo, free } => {
                let f = func.float;
                let s = if neg { 1u128 << (w - 1) } else { 0 };
                for e in [lo, lo + (1 << free) - 1] {
                    for frac in [0, 1, 2, f.sig_mask() >> 1, (f.sig_mask() >> 1) + 1, f.sig_mask() - 1, f.sig_mask()] {
                        out.push(s | ((e as u128) << f.sig) | frac);
                    }
                }
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

// ---------------------------------------------------------------------------
// Exhaustive sweeps of the 32-bit arguments.

/// FNV-1a over bytes.
fn fnv(h: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *h ^= b as u64;
        *h = h.wrapping_mul(0x0100_0000_01b3);
    }
}

/// Every 32-bit argument of `func` (which must take 32 bits): mismatches
/// against the specification, debug-build faults, and a digest of all results
/// (FNV-1a of the per-2^24-block FNV-1a digests of the little-endian result
/// bytes, in argument order).
pub fn exhaustive32(func: &Func, threads: usize, stride: u64) -> (u64, u64, u64, Option<u32>) {
    assert_eq!(func.in_bits(), 32);
    const BLOCK: u64 = 1 << 24;
    let nblocks = (1u64 << 32) / BLOCK;
    let next = std::sync::atomic::AtomicU64::new(0);
    let digests: Vec<std::sync::Mutex<(u64, u64, u64, Option<u32>)>> = (0..nblocks).map(|_| std::sync::Mutex::new((0, 0, 0, None))).collect();
    let ob = (func.out_bits() / 8) as usize;
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| {
                loop {
                    let blk = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if blk >= nblocks {
                        break;
                    }
                    let mut h = 0xcbf2_9ce4_8422_2325u64;
                    let (mut bad, mut faults, mut first) = (0u64, 0u64, None);
                    for x in (blk * BLOCK..(blk + 1) * BLOCK).step_by(stride as usize) {
                        let (got, fault) = conv::run(func, x as u128, Mutant::None);
                        let want = conv::reference::eval(func, x as u128);
                        if got != want {
                            bad += 1;
                            first.get_or_insert(x as u32);
                        }
                        faults += fault.is_some() as u64;
                        fnv(&mut h, &got.to_le_bytes()[..ob]);
                    }
                    *digests[blk as usize].lock().unwrap() = (h, bad, faults, first);
                }
            });
        }
    });
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let (mut bad, mut faults, mut first) = (0u64, 0u64, None);
    for d in &digests {
        let (bh, b, f, fi) = *d.lock().unwrap();
        fnv(&mut h, &bh.to_le_bytes());
        bad += b;
        faults += f;
        if first.is_none() {
            first = fi;
        }
    }
    (h, bad, faults, first)
}

/// File name of the sweep with `stride`.
pub fn exhaustive_file(stride: u64) -> String {
    if stride == 1 { String::from("exhaustive32.txt") } else { format!("stride{stride}.txt") }
}

/// Lines of `proofs/conv/exhaustive32.txt` (stride 1) or `stride<N>.txt`
/// (every N-th argument, the quick gate's sample).
pub fn exhaustive_text(threads: usize, stride: u64) -> (String, bool) {
    let mut text = if stride == 1 {
        String::from(
            "# floatproof: every 32-bit argument of the compiler_builtins 0.1.160 conversions that take 32 bits,\n\
             # model vs specification (`floatproof conv-cert exhaustive`). digest = FNV-1a over the per-2^24-block\n\
             # FNV-1a digests of the little-endian result bytes, in argument order.\n",
        )
    } else {
        format!(
            "# floatproof: every {stride}-th 32-bit argument (0, {stride}, 2*{stride}, ...) of the conversions that take 32 bits,\n\
             # model vs specification (`floatproof conv-cert exhaustive DIR {stride}`); the full sweep is exhaustive32.txt.\n\
             # digest = FNV-1a over the per-2^24-block FNV-1a digests of the little-endian result bytes.\n"
        )
    };
    let mut ok = true;
    for func in FUNCS.iter().filter(|f| f.in_bits() == 32) {
        let (h, bad, faults, first) = exhaustive32(func, threads, stride);
        ok &= bad == 0 && faults == 0;
        let _ = writeln!(
            text,
            "{} {} arguments={} mismatches={bad} faults={faults} digest={h:016x}{}",
            func.name(),
            func.symbol,
            (1u64 << 32) / stride,
            first.map(|x| format!(" first={x:#x}")).unwrap_or_default()
        );
    }
    (text, ok)
}

// ---------------------------------------------------------------------------
// Command line.

#[cfg(feature = "std")]
mod cli {
    use super::*;
    use std::time::Instant;

    fn threads() -> usize {
        std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4)
    }

    pub fn run(args: &[String]) -> bool {
        let sub = args.first().map(String::as_str).unwrap_or("");
        let dir = args.get(1).cloned().unwrap_or_else(|| String::from("proofs/conv"));
        match sub {
            "gen" | "check" => {
                let t = Instant::now();
                let (text, fails) = derive_all(threads());
                for f in fails.iter().take(20) {
                    println!("  FAIL {f}");
                }
                let path = format!("{dir}/intconv.cert");
                let fp = crate::cert::fingerprint(&text);
                let classes = text.lines().filter(|l| l.starts_with("C ")).count();
                let proved = text.lines().filter(|l| l.starts_with("F ") && l.ends_with(" proved")).count();
                let summary = format!("conv: {proved}/{} functions proved, {classes} classes, {} failures", FUNCS.len(), fails.len());
                if sub == "gen" {
                    std::fs::create_dir_all(&dir).expect("create directory");
                    std::fs::write(&path, &text).expect("write certificate");
                    println!("{summary} -> {path} ({:.1}s, fnv {fp:016x})", t.elapsed().as_secs_f64());
                    fails.is_empty()
                } else {
                    let same = std::fs::read_to_string(&path).unwrap_or_default() == text;
                    println!(
                        "{summary}; stored {path} {} ({:.1}s, fnv {fp:016x})",
                        if same { "matches byte for byte" } else { "DIFFERS" },
                        t.elapsed().as_secs_f64()
                    );
                    same && fails.is_empty()
                }
            }
            "mutate" => {
                let mut caught = 0;
                for (mu, name) in conv::MUTANTS {
                    let mut rejected = Vec::new();
                    let mut example = String::new();
                    for func in FUNCS.iter() {
                        let (_, fails) = derive_func(func, mu, true);
                        if let Some(f) = fails.first() {
                            rejected.push(func.name());
                            if example.is_empty() {
                                example = f.clone();
                            }
                        }
                    }
                    let ok = !rejected.is_empty();
                    caught += ok as usize;
                    println!(
                        "  mutant {name:20} {} ({} of {} functions fail{})",
                        if ok { "REJECTED" } else { "NOT REJECTED" },
                        rejected.len(),
                        FUNCS.len(),
                        if example.is_empty() { String::new() } else { format!("; {example}") }
                    );
                }
                println!("conv mutate: {caught} of {} injected defects rejected by the certificate", conv::MUTANTS.len());
                caught == conv::MUTANTS.len()
            }
            "smt" => {
                // smt [DIR] [MUTANT]: write one query per function
                let mu = match args.get(2) {
                    None => Mutant::None,
                    Some(n) => match conv::MUTANTS.iter().find(|(_, s)| s == n) {
                        Some((m, _)) => *m,
                        None => {
                            eprintln!("unknown mutant {n}");
                            return false;
                        }
                    },
                };
                std::fs::create_dir_all(&dir).expect("create directory");
                for func in FUNCS.iter() {
                    std::fs::write(format!("{dir}/{}", smt_file(func)), smt_query(func, mu)).expect("write query");
                }
                println!("conv smt: {} queries -> {dir}", FUNCS.len());
                true
            }
            "smt-check" => {
                // the committed queries are what the transcription generates
                let mut ok = true;
                for func in FUNCS.iter() {
                    let path = format!("{dir}/{}", smt_file(func));
                    let same = std::fs::read_to_string(&path).unwrap_or_default() == smt_query(func, Mutant::None);
                    if !same {
                        println!("  DIFFERS {path}");
                    }
                    ok &= same;
                }
                println!("conv smt-check: {} queries {}", FUNCS.len(), if ok { "regenerate byte for byte" } else { "DIFFER" });
                ok
            }
            "exhaustive" | "exhaustive-gen" => {
                // exhaustive [DIR] [STRIDE]: every STRIDE-th 32-bit argument (default 1: all),
                // compared with DIR/exhaustive32.txt or DIR/stride<N>.txt; `exhaustive-gen` writes it
                let stride: u64 = args.get(2).and_then(|s| s.parse().ok()).filter(|s: &u64| s.is_power_of_two() && *s <= 1 << 24).unwrap_or(1);
                let t = Instant::now();
                let (text, ok) = exhaustive_text(threads(), stride);
                let path = format!("{dir}/{}", exhaustive_file(stride));
                if sub == "exhaustive-gen" {
                    std::fs::create_dir_all(&dir).expect("create directory");
                    std::fs::write(&path, &text).expect("write");
                    print!("{text}");
                    return ok;
                }
                let same = std::fs::read_to_string(&path).unwrap_or_default() == text;
                print!("{}", text.lines().filter(|l| !l.starts_with('#')).map(|l| format!("  {l}\n")).collect::<String>());
                println!(
                    "conv exhaustive: 12 functions x 2^32/{stride} arguments, {}; stored {path} {} ({:.1}s)",
                    if ok { "0 mismatches, 0 faults" } else { "FAILURES" },
                    if same { "matches byte for byte" } else { "DIFFERS" },
                    t.elapsed().as_secs_f64()
                );
                ok && same
            }
            "values" => {
                // values SYMBOL: boundary arguments, one hex per line
                let Some(func) = args.get(1).and_then(|s| conv::find(s)) else {
                    eprintln!("values needs a function");
                    return false;
                };
                for v in boundary_values(func) {
                    println!("{v:x}");
                }
                true
            }
            _ => false,
        }
    }
}

#[cfg(feature = "std")]
pub use cli::run;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_cover() {
        for (lo, hi) in [(0u32, 126), (0, 1022), (255, 2046), (16511, 32766), (5, 5)] {
            let bs = blocks(lo, hi);
            let mut next = lo;
            for (s, f) in bs {
                assert_eq!(s, next);
                assert_eq!(s % (1 << f), 0);
                next = s + (1 << f);
            }
            assert_eq!(next, hi + 1);
        }
    }

    #[test]
    fn small_functions_prove() {
        for name in ["u32->f32", "i32->f32", "f32->i32", "f32->u32", "u64->f32", "f64->u32"] {
            let func = conv::find(name).unwrap();
            let (_, fails) = derive_func(func, Mutant::None, false);
            assert!(fails.is_empty(), "{name}: {fails:?}");
        }
    }

    #[test]
    fn mutants_fail_somewhere() {
        let f = conv::find("u64->f32").unwrap();
        assert!(!derive_func(f, Mutant::TiesAway, true).1.is_empty());
        assert!(!derive_func(f, Mutant::StickyU64F32, true).1.is_empty());
        let g = conv::find("f32->i32").unwrap();
        assert!(!derive_func(g, Mutant::NegSatMax, true).1.is_empty());
    }

    #[test]
    fn boundary_values_match() {
        for func in FUNCS.iter() {
            for x in boundary_values(func) {
                let (got, fault) = conv::run(func, x, Mutant::None);
                assert_eq!(fault, None);
                assert_eq!(got, conv::reference::eval(func, x), "{} {x:#x}", func.name());
            }
        }
    }
}
