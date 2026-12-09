//! Integer <-> float conversions of `compiler_builtins` 0.1.160
//! (`src/float/conv.rs`, crates.io tarball SHA-256
//! `6376049cfa92c0aa8b9ac95fae22184b981c658208d4ed8a1dc553cd83612895`; the copy
//! in rustc 1.97's `library/compiler-builtins` differs only in one `use` line).
//!
//! These are the functions Rust calls for `as` conversions that have no
//! hardware instruction: every 128-bit integer <-> float conversion, every
//! `f128` conversion, and the 64-bit ones on 32-bit targets.
//!
//! The model below is a line-by-line transcription of the pinned source,
//! written once over the [`Dom`] trait so that the same text runs three ways:
//!
//! * [`Concrete`]: on actual values (the exhaustive 2^32 sweeps and the
//!   differential harness in `research/floatproof/intconv`);
//! * the BDD domain of [`crate::conv_cert`]: on one class of inputs at a time
//!   (the case-split certificate, `proofs/conv/intconv.cert`);
//! * the SMT-LIB domain of [`crate::conv_cert`]: as bit-vector terms
//!   (the z3 queries, `proofs/conv/*.smt2`).
//!
//! Every operation is the Rust operator of the source with its debug-build
//! meaning: `<<`, `>>`, `+`, `-`, unary `-` and `cast_from` report an overflow
//! through [`Dom`] (a debug build would panic there), while `wrapping_shl`,
//! `wrapping_neg` and `as` wrap silently.
//!
//! [`reference`] is the specification, written from the IEEE 754 and Rust
//! definitions with plain integer arithmetic, not from the model.

/// All-ones mask of `w` bits (w <= 128).
pub const fn mask(w: u32) -> u128 {
    if w >= 128 { u128::MAX } else { (1u128 << w) - 1 }
}

/// An IEEE 754 binary format, with the constants of compiler-builtins'
/// `Float` trait.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FloatFmt {
    pub name: &'static str,
    /// `F::BITS`
    pub bits: u32,
    /// `F::SIG_BITS` (stored fraction bits)
    pub sig: u32,
}

impl FloatFmt {
    /// `F::EXP_BITS = BITS - SIG_BITS - 1`
    pub const fn exp_bits(&self) -> u32 {
        self.bits - self.sig - 1
    }
    /// `F::EXP_SAT = (1 << EXP_BITS) - 1`
    pub const fn exp_sat(&self) -> u32 {
        (1 << self.exp_bits()) - 1
    }
    /// `F::EXP_BIAS = EXP_SAT >> 1`
    pub const fn bias(&self) -> u32 {
        self.exp_sat() >> 1
    }
    /// `F::SIGN_MASK = 1 << (BITS - 1)`
    pub const fn sign_mask(&self) -> u128 {
        1u128 << (self.bits - 1)
    }
    /// `F::SIG_MASK = (1 << SIG_BITS) - 1`
    pub const fn sig_mask(&self) -> u128 {
        (1u128 << self.sig) - 1
    }
    /// `F::EXP_MASK = !(SIGN_MASK | SIG_MASK)`
    pub const fn exp_mask(&self) -> u128 {
        !(self.sign_mask() | self.sig_mask()) & mask(self.bits)
    }
    /// `F::ONE.to_bits()`
    pub const fn one_bits(&self) -> u128 {
        (self.bias() as u128) << self.sig
    }
}

pub const F32: FloatFmt = FloatFmt { name: "f32", bits: 32, sig: 23 };
pub const F64: FloatFmt = FloatFmt { name: "f64", bits: 64, sig: 52 };
pub const F128: FloatFmt = FloatFmt { name: "f128", bits: 128, sig: 112 };

/// A primitive integer type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IntFmt {
    pub bits: u32,
    pub signed: bool,
}

impl IntFmt {
    pub fn name(&self) -> alloc::string::String {
        alloc::format!("{}{}", if self.signed { 'i' } else { 'u' }, self.bits)
    }
    /// `I::MAX.ilog2()`
    pub const fn max_ilog2(&self) -> u32 {
        if self.signed { self.bits - 2 } else { self.bits - 1 }
    }
    /// `I::MAX` as bits.
    pub const fn max(&self) -> u128 {
        if self.signed { mask(self.bits - 1) } else { mask(self.bits) }
    }
    /// `I::MIN` as bits.
    pub const fn min(&self) -> u128 {
        if self.signed { 1u128 << (self.bits - 1) } else { 0 }
    }
}

pub const U32: IntFmt = IntFmt { bits: 32, signed: false };
pub const U64: IntFmt = IntFmt { bits: 64, signed: false };
pub const U128: IntFmt = IntFmt { bits: 128, signed: false };
pub const I32: IntFmt = IntFmt { bits: 32, signed: true };
pub const I64: IntFmt = IntFmt { bits: 64, signed: true };
pub const I128: IntFmt = IntFmt { bits: 128, signed: true };

/// Direction of a conversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    IntToFloat,
    FloatToInt,
}

/// One exported conversion function.
#[derive(Clone, Copy, Debug)]
pub struct Func {
    /// The symbol (x86 naming; ARM and PowerPC aliases call the same body).
    pub symbol: &'static str,
    pub dir: Dir,
    pub int: IntFmt,
    pub float: FloatFmt,
}

impl Func {
    /// `u128->f64` style name.
    pub fn name(&self) -> alloc::string::String {
        match self.dir {
            Dir::IntToFloat => alloc::format!("{}->{}", self.int.name(), self.float.name),
            Dir::FloatToInt => alloc::format!("{}->{}", self.float.name, self.int.name()),
        }
    }
    /// Width of the argument.
    pub fn in_bits(&self) -> u32 {
        match self.dir {
            Dir::IntToFloat => self.int.bits,
            Dir::FloatToInt => self.float.bits,
        }
    }
    /// Width of the result.
    pub fn out_bits(&self) -> u32 {
        match self.dir {
            Dir::IntToFloat => self.float.bits,
            Dir::FloatToInt => self.int.bits,
        }
    }
}

const fn i2f(symbol: &'static str, int: IntFmt, float: FloatFmt) -> Func {
    Func { symbol, dir: Dir::IntToFloat, int, float }
}
const fn f2i(symbol: &'static str, float: FloatFmt, int: IntFmt) -> Func {
    Func { symbol, dir: Dir::FloatToInt, int, float }
}

/// Every conversion in the pinned `conv.rs`, in source order. The `f128`
/// ones exist where compiler-builtins sets `f128_enabled` (x86-64 among them).
pub const FUNCS: [Func; 36] = [
    i2f("__floatunsisf", U32, F32),
    i2f("__floatunsidf", U32, F64),
    i2f("__floatundisf", U64, F32),
    i2f("__floatundidf", U64, F64),
    i2f("__floatuntisf", U128, F32),
    i2f("__floatuntidf", U128, F64),
    i2f("__floatunsitf", U32, F128),
    i2f("__floatunditf", U64, F128),
    i2f("__floatuntitf", U128, F128),
    i2f("__floatsisf", I32, F32),
    i2f("__floatsidf", I32, F64),
    i2f("__floatdisf", I64, F32),
    i2f("__floatdidf", I64, F64),
    i2f("__floattisf", I128, F32),
    i2f("__floattidf", I128, F64),
    i2f("__floatsitf", I32, F128),
    i2f("__floatditf", I64, F128),
    i2f("__floattitf", I128, F128),
    f2i("__fixunssfsi", F32, U32),
    f2i("__fixunssfdi", F32, U64),
    f2i("__fixunssfti", F32, U128),
    f2i("__fixunsdfsi", F64, U32),
    f2i("__fixunsdfdi", F64, U64),
    f2i("__fixunsdfti", F64, U128),
    f2i("__fixunstfsi", F128, U32),
    f2i("__fixunstfdi", F128, U64),
    f2i("__fixunstfti", F128, U128),
    f2i("__fixsfsi", F32, I32),
    f2i("__fixsfdi", F32, I64),
    f2i("__fixsfti", F32, I128),
    f2i("__fixdfsi", F64, I32),
    f2i("__fixdfdi", F64, I64),
    f2i("__fixdfti", F64, I128),
    f2i("__fixtfsi", F128, I32),
    f2i("__fixtfdi", F128, I64),
    f2i("__fixtfti", F128, I128),
];

/// Looks a function up by symbol or by `u128->f64` style name.
pub fn find(name: &str) -> Option<&'static Func> {
    FUNCS.iter().find(|f| f.symbol == name || f.name() == name)
}

/// Injected defects for the mutation gate. Each must be rejected by the
/// certificate (and by z3 in `verify-full`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mutant {
    None,
    /// `m_adj` without `& !m_base`: ties round up (away from zero).
    TiesAway,
    /// `m_adj` without the `!m_base` test: ties round down.
    TiesDown,
    /// u128->f64: sticky mask `0xFFFF_FFFF` narrowed to `0x3FF` (bit 10 lost).
    StickyU128F64,
    /// u64->f32: sticky mask `0xFFFF` narrowed to `0x7F` (bit 7 lost).
    StickyU64F32,
    /// u128->f32: the far sticky word `d2` dropped.
    StickyU128F32,
    /// u128->f32: `d1` shifted by 73 instead of 72 (round bit misplaced).
    RoundBitU128F32,
    /// `exp()` uses `EXP_BIAS - 2`: every exponent one too small.
    ExpOffByOne,
    /// float->int: in-range bound `int_max_exp + 1` (saturation one binade late).
    SatBoundary,
    /// float->int: NaN saturates (`out_of_bounds()` in the last branch).
    NanSaturates,
    /// float->signed int: negative overflow returns `I::MAX`.
    NegSatMax,
    /// signed int->float: sign taken from `i >> (BITS - 2)`.
    SignBitShift,
}

/// The mutants with a short name each, for logs and the CLI.
pub const MUTANTS: [(Mutant, &str); 11] = [
    (Mutant::TiesAway, "ties-away"),
    (Mutant::TiesDown, "ties-down"),
    (Mutant::StickyU128F64, "sticky-u128-f64"),
    (Mutant::StickyU64F32, "sticky-u64-f32"),
    (Mutant::StickyU128F32, "sticky-u128-f32"),
    (Mutant::RoundBitU128F32, "round-bit-u128-f32"),
    (Mutant::ExpOffByOne, "exp-off-by-one"),
    (Mutant::SatBoundary, "sat-boundary"),
    (Mutant::NanSaturates, "nan-saturates"),
    (Mutant::NegSatMax, "neg-sat-max"),
    (Mutant::SignBitShift, "sign-bit-shift"),
];

/// The operations the transcription uses, each with Rust's meaning for an
/// unsigned (or, where named, signed) primitive of the value's width.
/// Shift amounts are `u32` values of the same domain.
pub trait Dom: Sized {
    type V: Clone;
    /// A constant of `w` bits.
    fn lit(&mut self, w: u32, v: u128) -> Self::V;
    fn width(&self, a: &Self::V) -> u32;
    /// `a << b`; `b >= width` overflows.
    fn shl(&mut self, a: &Self::V, b: &Self::V) -> Self::V;
    /// `a.wrapping_shl(b)`: the amount is taken modulo the width.
    fn wrapping_shl(&mut self, a: &Self::V, b: &Self::V) -> Self::V;
    /// `a >> b` on an unsigned type; `b >= width` overflows.
    fn shr(&mut self, a: &Self::V, b: &Self::V) -> Self::V;
    /// `a >> b` on a signed type (arithmetic); `b >= width` overflows.
    fn sar(&mut self, a: &Self::V, b: &Self::V) -> Self::V;
    fn and(&mut self, a: &Self::V, b: &Self::V) -> Self::V;
    fn or(&mut self, a: &Self::V, b: &Self::V) -> Self::V;
    fn not(&mut self, a: &Self::V) -> Self::V;
    /// Unsigned `a + b`; a carry out overflows.
    fn add(&mut self, a: &Self::V, b: &Self::V) -> Self::V;
    /// Unsigned `a - b`; a borrow out overflows.
    fn sub(&mut self, a: &Self::V, b: &Self::V) -> Self::V;
    /// Signed `-a`; `a == MIN` overflows.
    fn neg(&mut self, a: &Self::V) -> Self::V;
    /// `a.wrapping_neg()`.
    fn wrapping_neg(&mut self, a: &Self::V) -> Self::V;
    /// `a as uW` from an unsigned type (zero-extend or truncate).
    fn cast(&mut self, a: &Self::V, w: u32) -> Self::V;
    /// `a as uW` from a signed type (sign-extend or truncate).
    fn cast_signed(&mut self, a: &Self::V, w: u32) -> Self::V;
    /// `CastFrom::cast_from` between unsigned types: debug builds assert the
    /// value fits (`try_from(..).is_ok()`), so a lost bit overflows.
    fn cast_checked(&mut self, a: &Self::V, w: u32) -> Self::V;
    /// `a.leading_zeros()` as a `u32`.
    fn clz(&mut self, a: &Self::V) -> Self::V;
    /// `a == b`, `a != b`, unsigned `a < b`, `a <= b`, as 1-bit values.
    fn eq(&mut self, a: &Self::V, b: &Self::V) -> Self::V;
    fn ne(&mut self, a: &Self::V, b: &Self::V) -> Self::V;
    fn ult(&mut self, a: &Self::V, b: &Self::V) -> Self::V;
    fn ule(&mut self, a: &Self::V, b: &Self::V) -> Self::V;
    /// `if c { t } else { e }`, with `c` a 1-bit value. Only the branch that
    /// runs may report overflows.
    fn branch(&mut self, c: &Self::V, t: impl FnOnce(&mut Self) -> Self::V, e: impl FnOnce(&mut Self) -> Self::V) -> Self::V;
}

// ---------------------------------------------------------------------------
// The transcription. Names and comments follow `src/float/conv.rs`.

/// `mod int_to_float`.
mod int_to_float {
    use super::{Dom, FloatFmt, IntFmt, Mutant};

    fn u32c<D: Dom>(d: &mut D, v: u32) -> D::V {
        d.lit(32, v as u128)
    }

    /// `fn exp<I, F>(n: u32) -> F::Int { F::Int::cast_from(F::EXP_BIAS - 1 + I::BITS - n) }`
    pub fn exp<D: Dom>(d: &mut D, i: IntFmt, f: FloatFmt, n: &D::V, mu: Mutant) -> D::V {
        let bias = if mu == Mutant::ExpOffByOne { f.bias() - 1 } else { f.bias() };
        let a = u32c(d, bias - 1 + i.bits);
        let s = d.sub(&a, n);
        d.cast_checked(&s, f.bits)
    }

    /// `fn m_adj<F>(m_base: F::Int, dropped_bits: F::Int) -> F::Int`
    pub fn m_adj<D: Dom>(d: &mut D, f: FloatFmt, m_base: &D::V, dropped_bits: &D::V, mu: Mutant) -> D::V {
        // let adj = (dropped_bits - ((dropped_bits >> (F::BITS - 1)) & !m_base)) >> (F::BITS - 1);
        let top = u32c(d, f.bits - 1);
        let t = d.shr(dropped_bits, &top);
        let adj = match mu {
            Mutant::TiesAway => t,
            Mutant::TiesDown => {
                let s = d.sub(dropped_bits, &t);
                d.shr(&s, &top)
            }
            _ => {
                let nm = d.not(m_base);
                let c = d.and(&t, &nm);
                let s = d.sub(dropped_bits, &c);
                d.shr(&s, &top)
            }
        };
        // m_base + adj
        d.add(m_base, &adj)
    }

    /// `fn repr<F>(e: F::Int, m: F::Int) -> F::Int { (e << F::SIG_BITS) + m }`
    pub fn repr<D: Dom>(d: &mut D, f: FloatFmt, e: &D::V, m: &D::V) -> D::V {
        let sb = u32c(d, f.sig);
        let es = d.shl(e, &sb);
        d.add(&es, m)
    }

    /// `fn shift_f_lt_i<I, F>() -> u32 { (I::BITS - F::BITS) + F::EXP_BITS }`
    pub fn shift_f_lt_i(i: IntFmt, f: FloatFmt) -> u32 {
        (i.bits - f.bits) + f.exp_bits()
    }

    /// `fn shift_f_gt_i<I, F>(n: u32) -> u32 { F::SIG_BITS - I::BITS + 1 + n }`
    pub fn shift_f_gt_i<D: Dom>(d: &mut D, i: IntFmt, f: FloatFmt, n: &D::V) -> D::V {
        let c = u32c(d, f.sig - i.bits + 1);
        d.add(&c, n)
    }

    /// `pub fn signed<I, F, Conv>(i: I, conv: Conv) -> F`
    pub fn signed<D: Dom>(d: &mut D, i: &D::V, it: IntFmt, f: FloatFmt, mu: Mutant, conv: impl FnOnce(&mut D, &D::V) -> D::V) -> D::V {
        // let sign_bit = F::Int::cast_from_lossy(i >> (I::BITS - 1)) << (F::BITS - 1);
        let k = if mu == Mutant::SignBitShift { it.bits - 2 } else { it.bits - 1 };
        let k = u32c(d, k);
        let s = d.sar(i, &k);
        let s = d.cast_signed(&s, f.bits);
        let top = u32c(d, f.bits - 1);
        let sign_bit = d.shl(&s, &top);
        // F::from_bits(conv(i.unsigned_abs()) | sign_bit)
        let ua = unsigned_abs(d, i);
        let c = conv(d, &ua);
        d.or(&c, &sign_bit)
    }

    /// core's `iN::unsigned_abs`: `self.wrapping_abs() as uN`, where
    /// `wrapping_abs` is `if self.is_negative() { self.wrapping_neg() } else { self }`.
    fn unsigned_abs<D: Dom>(d: &mut D, i: &D::V) -> D::V {
        let w = d.width(i);
        let top = d.lit(32, (w - 1) as u128);
        let sgn = d.shr(i, &top);
        let one = d.lit(w, 1);
        let neg = d.eq(&sgn, &one);
        d.branch(&neg, |d| d.wrapping_neg(i), |_| i.clone())
    }

    pub fn u32_to_f32_bits<D: Dom>(d: &mut D, i: &D::V, mu: Mutant) -> D::V {
        let (it, f) = (super::U32, super::F32);
        let zero = d.lit(32, 0);
        let is0 = d.eq(i, &zero);
        d.branch(
            &is0,
            |d| d.lit(32, 0),
            |d| {
                let n = d.clz(i);
                // Mantissa with implicit bit set (significant bits)
                // let m_base = (i << n) >> f32::EXP_BITS;
                let in_ = d.shl(i, &n);
                let eb = u32c(d, f.exp_bits());
                let m_base = d.shr(&in_, &eb);
                // Bits that will be dropped (insignificant bits)
                // let adj = (i << n) << (f32::SIG_BITS + 1);
                let in2 = d.shl(i, &n);
                let s1 = u32c(d, f.sig + 1);
                let adj = d.shl(&in2, &s1);
                let m = m_adj(d, f, &m_base, &adj, mu);
                let e = exp(d, it, f, &n, mu);
                let one = d.lit(f.bits, 1);
                let e = d.sub(&e, &one);
                repr(d, f, &e, &m)
            },
        )
    }

    pub fn u32_to_f64_bits<D: Dom>(d: &mut D, i: &D::V, mu: Mutant) -> D::V {
        let (it, f) = (super::U32, super::F64);
        let zero = d.lit(32, 0);
        let is0 = d.eq(i, &zero);
        d.branch(
            &is0,
            |d| d.lit(64, 0),
            |d| {
                let n = d.clz(i);
                // let m = (i as u64) << shift_f_gt_i::<u32, f64>(n);
                let iw = d.cast(i, 64);
                let sh = shift_f_gt_i(d, it, f, &n);
                let m = d.shl(&iw, &sh);
                let e = exp(d, it, f, &n, mu);
                let one = d.lit(f.bits, 1);
                let e = d.sub(&e, &one);
                repr(d, f, &e, &m)
            },
        )
    }

    pub fn u32_to_f128_bits<D: Dom>(d: &mut D, i: &D::V, mu: Mutant) -> D::V {
        let (it, f) = (super::U32, super::F128);
        let zero = d.lit(32, 0);
        let is0 = d.eq(i, &zero);
        d.branch(
            &is0,
            |d| d.lit(128, 0),
            |d| {
                let n = d.clz(i);
                // let m = (i as u64) << (shift_f_gt_i::<u32, f128>(n) - 64);
                let iw = d.cast(i, 64);
                let sh = shift_f_gt_i(d, it, f, &n);
                let c64 = u32c(d, 64);
                let sh = d.sub(&sh, &c64);
                let m = d.shl(&iw, &sh);
                // let e = exp::<u32, f128>(n) as u64 - 1;
                let e = exp(d, it, f, &n, mu);
                let e = d.cast(&e, 64);
                let one = d.lit(64, 1);
                let e = d.sub(&e, &one);
                // let h = (e << (f128::SIG_BITS - 64)) + m;
                let sb = u32c(d, f.sig - 64);
                let es = d.shl(&e, &sb);
                let h = d.add(&es, &m);
                // (h as u128) << 64
                let hw = d.cast(&h, 128);
                let c64 = u32c(d, 64);
                d.shl(&hw, &c64)
            },
        )
    }

    pub fn u64_to_f32_bits<D: Dom>(d: &mut D, i: &D::V, mu: Mutant) -> D::V {
        let (it, f) = (super::U64, super::F32);
        let n = d.clz(i);
        let i_m = d.wrapping_shl(i, &n);
        // Mantissa with implicit bit set
        // let m_base: u32 = (i_m >> shift_f_lt_i::<u64, f32>()) as u32;
        let sh = u32c(d, shift_f_lt_i(it, f));
        let mb = d.shr(&i_m, &sh);
        let m_base = d.cast(&mb, 32);
        // let adj = ((i_m >> f32::EXP_BITS) | i_m & 0xFFFF) as u32;
        let eb = u32c(d, f.exp_bits());
        let a1 = d.shr(&i_m, &eb);
        let mk = d.lit(64, if mu == Mutant::StickyU64F32 { 0x7F } else { 0xFFFF });
        let a2 = d.and(&i_m, &mk);
        let a = d.or(&a1, &a2);
        let adj = d.cast(&a, 32);
        let m = m_adj(d, f, &m_base, &adj, mu);
        // let e = if i == 0 { 0 } else { exp::<u64, f32>(n) - 1 };
        let z = d.lit(64, 0);
        let is0 = d.eq(i, &z);
        let e = d.branch(
            &is0,
            |d| d.lit(32, 0),
            |d| {
                let e = exp(d, it, f, &n, mu);
                let one = d.lit(32, 1);
                d.sub(&e, &one)
            },
        );
        repr(d, f, &e, &m)
    }

    pub fn u64_to_f64_bits<D: Dom>(d: &mut D, i: &D::V, mu: Mutant) -> D::V {
        let (it, f) = (super::U64, super::F64);
        let zero = d.lit(64, 0);
        let is0 = d.eq(i, &zero);
        d.branch(
            &is0,
            |d| d.lit(64, 0),
            |d| {
                let n = d.clz(i);
                // let m_base = (i << n) >> f64::EXP_BITS;
                let in_ = d.shl(i, &n);
                let eb = u32c(d, f.exp_bits());
                let m_base = d.shr(&in_, &eb);
                // let adj = (i << n) << (f64::SIG_BITS + 1);
                let in2 = d.shl(i, &n);
                let s1 = u32c(d, f.sig + 1);
                let adj = d.shl(&in2, &s1);
                let m = m_adj(d, f, &m_base, &adj, mu);
                let e = exp(d, it, f, &n, mu);
                let one = d.lit(64, 1);
                let e = d.sub(&e, &one);
                repr(d, f, &e, &m)
            },
        )
    }

    pub fn u64_to_f128_bits<D: Dom>(d: &mut D, i: &D::V, mu: Mutant) -> D::V {
        let (it, f) = (super::U64, super::F128);
        let zero = d.lit(64, 0);
        let is0 = d.eq(i, &zero);
        d.branch(
            &is0,
            |d| d.lit(128, 0),
            |d| {
                let n = d.clz(i);
                // let m = (i as u128) << shift_f_gt_i::<u64, f128>(n);
                let iw = d.cast(i, 128);
                let sh = shift_f_gt_i(d, it, f, &n);
                let m = d.shl(&iw, &sh);
                let e = exp(d, it, f, &n, mu);
                let one = d.lit(128, 1);
                let e = d.sub(&e, &one);
                repr(d, f, &e, &m)
            },
        )
    }

    pub fn u128_to_f32_bits<D: Dom>(d: &mut D, i: &D::V, mu: Mutant) -> D::V {
        let (it, f) = (super::U128, super::F32);
        let n = d.clz(i);
        let i_m = d.wrapping_shl(i, &n); // Mantissa, shifted so the first bit is nonzero
        // let m_base: u32 = (i_m >> shift_f_lt_i::<u128, f32>()) as u32;
        let sh = u32c(d, shift_f_lt_i(it, f));
        let mb = d.shr(&i_m, &sh);
        let m_base = d.cast(&mb, 32);
        // let d1: u32 = (i_m >> (u128::BITS - f32::BITS - f32::SIG_BITS - 1)).cast_lossy();
        let k = 128 - f.bits - f.sig - 1 + (mu == Mutant::RoundBitU128F32) as u32;
        let k = u32c(d, k);
        let d1 = d.shr(&i_m, &k);
        let d1 = d.cast(&d1, 32);
        // let d2: u32 = (i_m << f32::BITS >> f32::BITS != 0).into();
        let fb = u32c(d, f.bits);
        let t = d.shl(&i_m, &fb);
        let t = d.shr(&t, &fb);
        let z = d.lit(128, 0);
        let nz = d.ne(&t, &z);
        let d2 = d.cast(&nz, 32);
        // let adj = d1 | d2;
        let adj = if mu == Mutant::StickyU128F32 { d1 } else { d.or(&d1, &d2) };
        let m = m_adj(d, f, &m_base, &adj, mu);
        let is0 = d.eq(i, &z);
        let e = d.branch(
            &is0,
            |d| d.lit(32, 0),
            |d| {
                let e = exp(d, it, f, &n, mu);
                let one = d.lit(32, 1);
                d.sub(&e, &one)
            },
        );
        repr(d, f, &e, &m)
    }

    pub fn u128_to_f64_bits<D: Dom>(d: &mut D, i: &D::V, mu: Mutant) -> D::V {
        let (it, f) = (super::U128, super::F64);
        let n = d.clz(i);
        let i_m = d.wrapping_shl(i, &n);
        // let m_base: u64 = (i_m >> shift_f_lt_i::<u128, f64>()) as u64;
        let sh = u32c(d, shift_f_lt_i(it, f));
        let mb = d.shr(&i_m, &sh);
        let m_base = d.cast(&mb, 64);
        // let adj = ((i_m >> f64::EXP_BITS) | i_m & 0xFFFF_FFFF) as u64;
        let eb = u32c(d, f.exp_bits());
        let a1 = d.shr(&i_m, &eb);
        let mk = d.lit(128, if mu == Mutant::StickyU128F64 { 0x3FF } else { 0xFFFF_FFFF });
        let a2 = d.and(&i_m, &mk);
        let a = d.or(&a1, &a2);
        let adj = d.cast(&a, 64);
        let m = m_adj(d, f, &m_base, &adj, mu);
        let z = d.lit(128, 0);
        let is0 = d.eq(i, &z);
        let e = d.branch(
            &is0,
            |d| d.lit(64, 0),
            |d| {
                let e = exp(d, it, f, &n, mu);
                let one = d.lit(64, 1);
                d.sub(&e, &one)
            },
        );
        repr(d, f, &e, &m)
    }

    pub fn u128_to_f128_bits<D: Dom>(d: &mut D, i: &D::V, mu: Mutant) -> D::V {
        let (it, f) = (super::U128, super::F128);
        let zero = d.lit(128, 0);
        let is0 = d.eq(i, &zero);
        d.branch(
            &is0,
            |d| d.lit(128, 0),
            |d| {
                let n = d.clz(i);
                // let m_base = (i << n) >> f128::EXP_BITS;
                let in_ = d.shl(i, &n);
                let eb = u32c(d, f.exp_bits());
                let m_base = d.shr(&in_, &eb);
                // let adj = (i << n) << (f128::SIG_BITS + 1);
                let in2 = d.shl(i, &n);
                let s1 = u32c(d, f.sig + 1);
                let adj = d.shl(&in2, &s1);
                let m = m_adj(d, f, &m_base, &adj, mu);
                let e = exp(d, it, f, &n, mu);
                let one = d.lit(128, 1);
                let e = d.sub(&e, &one);
                repr(d, f, &e, &m)
            },
        )
    }
}

/// `fn float_to_int_inner<F, I, FnFoo, FnOob>(fbits, map_inbounds, out_of_bounds) -> I`,
/// with `float_to_unsigned_int` / `float_to_signed_int` supplying `fbits`
/// and the two closures. `fb` is `f.to_bits()`.
fn float_to_int<D: Dom>(d: &mut D, f: FloatFmt, it: IntFmt, fb: &D::V, mu: Mutant) -> D::V {
    let w = f.bits;
    let b = it.bits;
    // float_to_signed_int: f.to_bits() & !F::SIGN_MASK; f.is_sign_negative()
    let top = d.lit(32, (w - 1) as u128);
    let sgn = d.shr(fb, &top);
    let one_w = d.lit(w, 1);
    let negative = d.eq(&sgn, &one_w);
    let fbits = if it.signed {
        let nm = d.lit(w, !f.sign_mask() & mask(w));
        d.and(fb, &nm)
    } else {
        fb.clone()
    };
    let out_of_bounds = |d: &mut D| -> D::V {
        if it.signed {
            // if f.is_sign_negative() { I::MIN } else { I::MAX }
            let min = if mu == Mutant::NegSatMax { it.max() } else { it.min() };
            d.branch(&negative, |d| d.lit(b, min), |d| d.lit(b, it.max()))
        } else {
            d.lit(b, it.max())
        }
    };
    // let int_max_exp = F::EXP_BIAS + I::MAX.ilog2() + 1;
    // let foobar = F::EXP_BIAS + I::Unsigned::BITS - 1;
    let int_max_exp = f.bias() + it.max_ilog2() + 1 + (mu == Mutant::SatBoundary) as u32;
    let foobar = f.bias() + b - 1;
    // if fbits < F::ONE.to_bits()
    let one = d.lit(w, f.one_bits());
    let c1 = d.ult(&fbits, &one);
    d.branch(
        &c1,
        // < 0 gets rounded to 0
        |d| d.lit(b, 0),
        |d| {
            // else if fbits < F::Int::cast_from(int_max_exp) << F::SIG_BITS
            let ime = d.lit(32, int_max_exp as u128);
            let ime = d.cast_checked(&ime, w);
            let sb = d.lit(32, f.sig as u128);
            let lim = d.shl(&ime, &sb);
            let c2 = d.ult(&fbits, &lim);
            d.branch(
                &c2,
                // >= 1, < integer max
                |d| {
                    let m_base = if b >= w {
                        // I::Unsigned::cast_from(fbits) << (I::BITS - F::SIG_BITS - 1)
                        let x = d.cast_checked(&fbits, b);
                        let k = d.lit(32, (b - f.sig - 1) as u128);
                        d.shl(&x, &k)
                    } else {
                        // I::Unsigned::cast_from_lossy(fbits >> (F::SIG_BITS - I::BITS + 1))
                        let k = d.lit(32, (f.sig - b + 1) as u128);
                        let x = d.shr(&fbits, &k);
                        d.cast(&x, b)
                    };
                    // let m: I::Unsigned = (I::Unsigned::ONE << (I::BITS - 1)) | m_base;
                    let o = d.lit(b, 1);
                    let k = d.lit(32, (b - 1) as u128);
                    let hb = d.shl(&o, &k);
                    let m = d.or(&hb, &m_base);
                    // let s: u32 = (foobar) - u32::cast_from(fbits >> F::SIG_BITS);
                    let fz = d.lit(32, foobar as u128);
                    let sb = d.lit(32, f.sig as u128);
                    let e = d.shr(&fbits, &sb);
                    let e = d.cast_checked(&e, 32);
                    let s = d.sub(&fz, &e);
                    // let unsigned = m >> s;
                    let unsigned = d.shr(&m, &s);
                    // map_inbounds(I::from_unsigned(unsigned))
                    if it.signed { d.branch(&negative, |d| d.neg(&unsigned), |_| unsigned.clone()) } else { unsigned }
                },
                |d| {
                    // else if fbits <= F::EXP_MASK
                    let em = d.lit(w, f.exp_mask());
                    let c3 = d.ule(&fbits, &em);
                    d.branch(
                        &c3,
                        // >= max (incl. inf)
                        |d| out_of_bounds(d),
                        |d| if mu == Mutant::NanSaturates { out_of_bounds(d) } else { d.lit(b, 0) },
                    )
                },
            )
        },
    )
}

/// Runs the transcription of `func` on `x` (`func.in_bits()` wide) and
/// returns the result bits (`func.out_bits()` wide).
pub fn model<D: Dom>(d: &mut D, func: &Func, x: &D::V, mu: Mutant) -> D::V {
    use int_to_float as m;
    let f = func.float;
    match func.dir {
        Dir::FloatToInt => float_to_int(d, f, func.int, x, mu),
        Dir::IntToFloat => {
            let conv = |d: &mut D, u: &D::V| -> D::V {
                match (func.int.bits, f.bits) {
                    (32, 32) => m::u32_to_f32_bits(d, u, mu),
                    (32, 64) => m::u32_to_f64_bits(d, u, mu),
                    (32, 128) => m::u32_to_f128_bits(d, u, mu),
                    (64, 32) => m::u64_to_f32_bits(d, u, mu),
                    (64, 64) => m::u64_to_f64_bits(d, u, mu),
                    (64, 128) => m::u64_to_f128_bits(d, u, mu),
                    (128, 32) => m::u128_to_f32_bits(d, u, mu),
                    (128, 64) => m::u128_to_f64_bits(d, u, mu),
                    _ => m::u128_to_f128_bits(d, u, mu),
                }
            };
            if func.int.signed { m::signed(d, x, func.int, f, mu, conv) } else { conv(d, x) }
        }
    }
}

// ---------------------------------------------------------------------------
// Concrete domain.

/// A concrete value: `w` bits in the low end of `v`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cv {
    pub w: u32,
    pub v: u128,
}

/// Runs the model on actual values. `fault` records the first operation that
/// would panic in a debug build (none is expected).
#[derive(Default)]
pub struct Concrete {
    pub fault: Option<&'static str>,
}

impl Concrete {
    // Shift amounts are u32 values; the width is a power of two.
    #[inline]
    fn amount(&mut self, a: &Cv, b: &Cv) -> u32 {
        let k = b.v as u32;
        if k >= a.w {
            self.fault.get_or_insert("shift overflow");
        }
        k & (a.w - 1)
    }
}

fn cv(w: u32, v: u128) -> Cv {
    Cv { w, v: v & mask(w) }
}

impl Dom for Concrete {
    type V = Cv;
    fn lit(&mut self, w: u32, v: u128) -> Cv {
        cv(w, v)
    }
    fn width(&self, a: &Cv) -> u32 {
        a.w
    }
    fn shl(&mut self, a: &Cv, b: &Cv) -> Cv {
        let k = self.amount(a, b);
        cv(a.w, a.v << k)
    }
    fn wrapping_shl(&mut self, a: &Cv, b: &Cv) -> Cv {
        cv(a.w, a.v << (b.v as u32 & (a.w - 1)))
    }
    fn shr(&mut self, a: &Cv, b: &Cv) -> Cv {
        let k = self.amount(a, b);
        cv(a.w, a.v >> k)
    }
    fn sar(&mut self, a: &Cv, b: &Cv) -> Cv {
        let k = self.amount(a, b);
        let neg = a.v >> (a.w - 1) & 1 == 1;
        let r = a.v >> k;
        cv(a.w, if neg { r | (mask(a.w) & !(mask(a.w) >> k)) } else { r })
    }
    fn and(&mut self, a: &Cv, b: &Cv) -> Cv {
        cv(a.w, a.v & b.v)
    }
    fn or(&mut self, a: &Cv, b: &Cv) -> Cv {
        cv(a.w, a.v | b.v)
    }
    fn not(&mut self, a: &Cv) -> Cv {
        cv(a.w, !a.v)
    }
    fn add(&mut self, a: &Cv, b: &Cv) -> Cv {
        let (s, c) = a.v.overflowing_add(b.v);
        if c || s > mask(a.w) {
            self.fault.get_or_insert("add overflow");
        }
        cv(a.w, s)
    }
    fn sub(&mut self, a: &Cv, b: &Cv) -> Cv {
        if b.v > a.v {
            self.fault.get_or_insert("sub overflow");
        }
        cv(a.w, a.v.wrapping_sub(b.v))
    }
    fn neg(&mut self, a: &Cv) -> Cv {
        if a.v == 1u128 << (a.w - 1) {
            self.fault.get_or_insert("neg overflow");
        }
        cv(a.w, a.v.wrapping_neg())
    }
    fn wrapping_neg(&mut self, a: &Cv) -> Cv {
        cv(a.w, a.v.wrapping_neg())
    }
    fn cast(&mut self, a: &Cv, w: u32) -> Cv {
        cv(w, a.v)
    }
    fn cast_signed(&mut self, a: &Cv, w: u32) -> Cv {
        let neg = a.v >> (a.w - 1) & 1 == 1;
        cv(w, if neg { a.v | !mask(a.w) } else { a.v })
    }
    fn cast_checked(&mut self, a: &Cv, w: u32) -> Cv {
        if a.v > mask(w) {
            self.fault.get_or_insert("cast_from loses bits");
        }
        cv(w, a.v)
    }
    fn clz(&mut self, a: &Cv) -> Cv {
        cv(32, (a.v.leading_zeros() - (128 - a.w)) as u128)
    }
    fn eq(&mut self, a: &Cv, b: &Cv) -> Cv {
        cv(1, (a.v == b.v) as u128)
    }
    fn ne(&mut self, a: &Cv, b: &Cv) -> Cv {
        cv(1, (a.v != b.v) as u128)
    }
    fn ult(&mut self, a: &Cv, b: &Cv) -> Cv {
        cv(1, (a.v < b.v) as u128)
    }
    fn ule(&mut self, a: &Cv, b: &Cv) -> Cv {
        cv(1, (a.v <= b.v) as u128)
    }
    fn branch(&mut self, c: &Cv, t: impl FnOnce(&mut Self) -> Cv, e: impl FnOnce(&mut Self) -> Cv) -> Cv {
        if c.v != 0 { t(self) } else { e(self) }
    }
}

/// The model on one concrete argument: result bits and the first debug-build
/// fault, if any.
pub fn run(func: &Func, x: u128, mu: Mutant) -> (u128, Option<&'static str>) {
    let mut d = Concrete::default();
    let xv = cv(func.in_bits(), x);
    let r = model(&mut d, func, &xv, mu);
    (r.v, d.fault)
}

// ---------------------------------------------------------------------------
// Specification.

/// The specification of both directions, from the definitions:
///
/// * integer -> float: the float nearest to the integer, ties to the even
///   significand, overflowing to +-infinity (IEEE 754 roundTiesToEven); zero
///   gives +0.0;
/// * float -> integer: Rust's `as`: truncate toward zero, NaN -> 0, values
///   below `I::MIN` -> `I::MIN`, above `I::MAX` -> `I::MAX`.
///
/// Plain integer arithmetic on the value's binary expansion; no shifting
/// tricks shared with the model.
pub mod reference {
    use super::{FloatFmt, Func, IntFmt, mask};

    /// Bits of the float nearest to the unsigned integer `a` (< 2^128).
    pub fn round_unsigned(a: u128, f: FloatFmt) -> u128 {
        if a == 0 {
            return 0;
        }
        let p = f.sig + 1; // precision
        let k = 127 - a.leading_zeros(); // a in [2^k, 2^(k+1))
        let (mut sig, mut e) = if k < p {
            (a << (p - 1 - k), k) // exact: sig in [2^(p-1), 2^p)
        } else {
            let d = k - (p - 1); // dropped bits
            let q = a >> d;
            let r = a - (q << d); // 0 <= r < 2^d
            let half = 1u128 << (d - 1);
            let up = r > half || (r == half && q % 2 == 1);
            (q + up as u128, k)
        };
        if sig == 1u128 << p {
            sig >>= 1;
            e += 1;
        }
        let biased = f.bias() as u128 + e as u128;
        if biased >= f.exp_sat() as u128 {
            return f.exp_mask(); // +infinity
        }
        (biased << f.sig) | (sig & f.sig_mask())
    }

    /// Integer -> float: `x` is the argument's bit pattern.
    pub fn int_to_float(x: u128, it: IntFmt, f: FloatFmt) -> u128 {
        let x = x & mask(it.bits);
        let neg = it.signed && (x >> (it.bits - 1)) & 1 == 1;
        // magnitude of the two's complement value
        let a = if neg { (mask(it.bits) - x) + 1 } else { x };
        let r = round_unsigned(a, f);
        if neg { r | f.sign_mask() } else { r }
    }

    /// Float -> integer: `fb` is the float's bit pattern; the result is the
    /// integer's bit pattern.
    pub fn float_to_int(fb: u128, f: FloatFmt, it: IntFmt) -> u128 {
        let fb = fb & mask(f.bits);
        let neg = fb >> (f.bits - 1) == 1;
        let ef = ((fb >> f.sig) & f.exp_sat() as u128) as i64;
        let frac = fb & f.sig_mask();
        let b = it.bits;
        if ef == f.exp_sat() as i64 {
            if frac != 0 {
                return 0; // NaN
            }
            return if neg { it.min() } else { it.max() }; // infinities saturate
        }
        // |value| = sig * 2^e2
        let (sig, e2) = if ef == 0 { (frac, 1 - f.bias() as i64 - f.sig as i64) } else { (frac | 1u128 << f.sig, ef - f.bias() as i64 - f.sig as i64) };
        // t = trunc(|value|) when it is below 2^b, otherwise None ("too big")
        let t: Option<u128> = if sig == 0 {
            Some(0)
        } else if e2 >= 0 {
            let bits = 128 - sig.leading_zeros() as i64; // sig < 2^bits
            if bits + e2 > b as i64 { None } else { Some(sig << e2) }
        } else if -e2 >= 128 {
            Some(0)
        } else {
            Some(sig >> (-e2))
        };
        let t = t.filter(|&t| b == 128 || t >> b == 0);
        if it.signed {
            let lim = 1u128 << (b - 1); // |MIN|
            match (neg, t) {
                (false, Some(t)) if t < lim => t,
                (false, _) => it.max(),
                (true, Some(t)) if t <= lim => t.wrapping_neg() & mask(b),
                (true, _) => it.min(),
            }
        } else {
            match (neg, t) {
                (true, _) => 0, // trunc is 0 for (-1, 0), and saturates to 0 below
                (false, Some(t)) => t,
                (false, None) => it.max(),
            }
        }
    }

    /// The specification of `func` on argument bits `x`.
    pub fn eval(func: &Func, x: u128) -> u128 {
        match func.dir {
            super::Dir::IntToFloat => int_to_float(x, func.int, func.float),
            super::Dir::FloatToInt => float_to_int(x, func.float, func.int),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_matches_reference_on_edges() {
        for func in FUNCS.iter() {
            let w = func.in_bits();
            let mut xs = alloc::vec![0u128, 1, 2, 3, mask(w), mask(w) - 1, 1u128 << (w - 1), (1u128 << (w - 1)) - 1];
            for k in 0..w {
                for delta in [0u128, 1, 2, 3] {
                    xs.push((1u128 << k).wrapping_add(delta) & mask(w));
                    xs.push((1u128 << k).wrapping_sub(delta) & mask(w));
                }
            }
            for &x in &xs {
                let (got, fault) = run(func, x, Mutant::None);
                assert_eq!(fault, None, "{} {x:#x}", func.name());
                assert_eq!(got, reference::eval(func, x), "{} {x:#x}", func.name());
            }
        }
    }

    #[test]
    fn reference_matches_native_casts() {
        let mut s = 0x9E3779B97F4A7C15u64;
        let mut next = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        for _ in 0..200_000 {
            let r = next();
            let k = (r % 64) as u32;
            let x = (next() as u128) << 64 | next() as u128;
            let x = x >> (k * 2);
            assert_eq!(reference::int_to_float(x, U128, F64) as u64, (x as f64).to_bits());
            assert_eq!(reference::int_to_float(x, U128, F32) as u32, (x as f32).to_bits());
            assert_eq!(reference::int_to_float(x, I128, F64) as u64, (x as i128 as f64).to_bits());
            assert_eq!(reference::int_to_float(x as u64 as u128, U64, F32) as u32, (x as u64 as f32).to_bits());
            assert_eq!(reference::int_to_float(x as u64 as u128, I64, F64) as u64, (x as u64 as i64 as f64).to_bits());
            let fb = next();
            let fv = f64::from_bits(fb);
            assert_eq!(reference::float_to_int(fb as u128, F64, U128), fv as u128);
            assert_eq!(reference::float_to_int(fb as u128, F64, I128) as i128, fv as i128);
            assert_eq!(reference::float_to_int(fb as u128, F64, I32) as u32 as i32, fv as i32);
            assert_eq!(reference::float_to_int(fb as u128, F64, U64) as u64, fv as u64);
            let gb = next() as u32;
            let gv = f32::from_bits(gb);
            assert_eq!(reference::float_to_int(gb as u128, F32, U128), gv as u128);
            assert_eq!(reference::float_to_int(gb as u128, F32, I64) as u64 as i64, gv as i64);
        }
    }
}
