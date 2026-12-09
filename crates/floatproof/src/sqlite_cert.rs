//! Certificate that SQLite 3.55.0's default `CAST(CAST(x AS TEXT) AS REAL)`
//! returns `x` for every finite double (except that `-0.0` prints as `0.0`),
//! plus exact counts of how often its n-digit rounding differs from the
//! correctly rounded n digits. The argument is in SQLITE.md; in short:
//!
//! * **T lines**: every power of ten SQLite can use, with the error of the
//!   96-bit `pm` that `sqlite3Fp10Convert2` multiplies by (`pm - P` in units
//!   of `2^-96 P`'s last bit) and of the 64-bit power `sqlite3Fp2Convert10`
//!   uses.
//! * **Lemma W** (any word sizes, proved in SQLITE.md, checked exhaustively at
//!   small sizes by [`lemma_w`]): the code's unrounded value is the exact
//!   unrounded value of some `t` with `|t - tau| <= (2 + |pm - P|) 2^-32` in
//!   units of `hi`'s last bit. With the per-`p` facts of the **P lines** this
//!   gives: `sqlite3Fp10Convert2(d, p)` is the correctly rounded double of
//!   `d * 10^p` whenever that value is more than `2^-38` ulp away from every
//!   rounding boundary.
//! * **R lines**: per binade (and subnormal bit length), the 17-digit output
//!   is within `x`'s rounding interval with that margin: the error of the
//!   18/19-digit intermediate `D` (one rounding plus the 64-bit power's error)
//!   plus half a unit of the 17th digit stays below half an ulp.
//!   **I lines**: the powers of two, whose interval is lopsided, one by one.
//! * The shortened outputs (`99…`/`000…` runs) are tested by SQLite itself
//!   with the same `sqlite3Fp10Convert2`; the text reads back with the same
//!   call except for integers in fixed notation (exact tables, SQLITE.md §5)
//!   and one-digit mantissas in exponent notation (**Z line**, all of them).
//!   **K line**: every (digit count, decimal point) class of the `%!.17g`
//!   text reads back as the predicted call.
//! * **F line**: how many doubles round-trip with their correctly rounded 15
//!   digits (floor_sum per section). [`mismatch`] counts, by the same method,
//!   the doubles whose n-digit rounding differs from the correctly rounded n
//!   digits (`floatproof sqlite-cert counts`; not part of the certificate).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;

use crate::bigint::{Big, count_mod_window, floor_sum};
use crate::reference::ratio;
use crate::sqlite::{self as sq, Path, Tables};

/// Margin the parse lemma needs, as a power of two of the ulp: `2^-38`.
pub const MARGIN_LOG2: u32 = 38;

/// A signed fraction (not necessarily in lowest terms).
#[derive(Clone, Debug)]
pub struct Q {
    pub neg: bool,
    pub n: Big,
    pub d: Big,
}

impl Q {
    pub fn new(n: Big, d: Big) -> Q {
        Q { neg: false, n, d }
    }
    pub fn int(x: u64) -> Q {
        Q::new(Big::from_u64(x), Big::one())
    }
    pub fn big(x: Big) -> Q {
        Q::new(x, Big::one())
    }
    /// `x * 2^e2 * 10^e10`.
    pub fn r(x: u64, e2: i32, e10: i32) -> Q {
        let (n, d) = ratio(&Big::from_u64(x), e2, e10);
        Q::new(n, d)
    }
    pub fn rb(x: &Big, e2: i32, e10: i32) -> Q {
        let (n, d) = ratio(x, e2, e10);
        Q::new(n, d)
    }
    fn signed(&self) -> (bool, Big) {
        (self.neg && !self.n.is_zero(), self.n.clone())
    }
    pub fn mul(&self, o: &Q) -> Q {
        Q { neg: self.neg != o.neg, n: self.n.mul(&o.n), d: self.d.mul(&o.d) }
    }
    pub fn add(&self, o: &Q) -> Q {
        let a = self.n.mul(&o.d);
        let b = o.n.mul(&self.d);
        let d = self.d.mul(&o.d);
        let (sa, _) = self.signed();
        let (sb, _) = o.signed();
        if sa == sb {
            Q { neg: sa, n: a.add(&b), d }
        } else if a >= b {
            Q { neg: sa, n: a.sub(&b), d }
        } else {
            Q { neg: sb, n: b.sub(&a), d }
        }
    }
    pub fn neg(&self) -> Q {
        Q { neg: !self.neg, n: self.n.clone(), d: self.d.clone() }
    }
    pub fn sub(&self, o: &Q) -> Q {
        self.add(&o.neg())
    }
    pub fn abs(&self) -> Q {
        Q { neg: false, n: self.n.clone(), d: self.d.clone() }
    }
    pub fn is_neg(&self) -> bool {
        self.neg && !self.n.is_zero()
    }
    pub fn is_zero(&self) -> bool {
        self.n.is_zero()
    }
    pub fn cmpq(&self, o: &Q) -> Ordering {
        let z = self.sub(o);
        if z.is_zero() {
            Ordering::Equal
        } else if z.is_neg() {
            Ordering::Less
        } else {
            Ordering::Greater
        }
    }
    /// `floor(self * 2^k)` as a signed decimal string.
    pub fn floor_scaled(&self, k: u32) -> String {
        let (q, r) = self.n.shl(k).divrem(&self.d);
        if self.is_neg() {
            let q = if r.is_zero() { q } else { q.add_u64(1) };
            if q.is_zero() { String::from("0") } else { format!("-{q}") }
        } else {
            format!("{q}")
        }
    }
    pub fn floor(&self) -> Big {
        assert!(!self.is_neg());
        self.n.div(&self.d)
    }
}

/// `10^p * 2^(95 - lp)`, the exact value SQLite's 96-bit power approximates.
pub fn p96(p: i32) -> Q {
    Q::r(1, 95 - sq::pwr10to2(p), p)
}

/// One `T` line per power of ten and the table summary.
pub struct TableFacts {
    pub lines: Vec<String>,
    pub summary: String,
    /// `max |pm - P|` over all p.
    pub dmax: Q,
    /// p with `pm - P` in `[0, 1)` (the lemma's exact case holds).
    pub ceil_ok: Vec<bool>,
}

fn idx(p: i32) -> usize {
    (p - sq::POWERSOF10_FIRST) as usize
}

pub fn table_facts(t: &Tables, fails: &mut Vec<String>) -> TableFacts {
    let mut lines = Vec::new();
    let (mut exact, mut ceil, mut other) = (0, 0, 0);
    let mut dmax = Q::int(0);
    let (mut d96min, mut d96max, mut d64min, mut d64max): (Option<Q>, Option<Q>, Option<Q>, Option<Q>) = (None, None, None, None);
    let mut ceil_ok = Vec::new();
    for p in sq::POWERSOF10_FIRST..=sq::POWERSOF10_LAST {
        let (h, l) = sq::power_of_ten(t, p);
        let (ph, pl) = sq::scaler(t, p);
        let pr = p96(p);
        if pr.cmpq(&Q::r(1, 95, 0)) == Ordering::Less || pr.cmpq(&Q::r(1, 96, 0)) != Ordering::Less {
            fails.push(format!("T {p}: 10^p * 2^(95-lp) outside [2^95, 2^96)"));
        }
        if h >> 63 != 1 {
            fails.push(format!("T {p}: top bit of the power clear"));
        }
        if l != 0 && h == u64::MAX {
            fails.push(format!("T {p}: pwr10h++ overflows"));
        }
        let pm = Big::from_u64(ph).shl(32).sub(&Big::from_u64(pl));
        let d96 = Q::big(pm).sub(&pr);
        let d64 = Q::int(h).sub(&pr.mul(&Q::r(1, -32, 0)));
        let flag = if d96.is_zero() {
            exact += 1;
            "exact"
        } else if !d96.is_neg() && d96.cmpq(&Q::int(1)) == Ordering::Less {
            ceil += 1;
            "ceil"
        } else {
            other += 1;
            "nonceil"
        };
        ceil_ok.push(flag != "nonceil");
        if d96.abs().cmpq(&dmax) == Ordering::Greater {
            dmax = d96.abs();
        }
        let upd = |slot: &mut Option<Q>, v: &Q, less: bool| {
            let take = match slot {
                None => true,
                Some(s) => (v.cmpq(s) == Ordering::Less) == less && v.cmpq(s) != Ordering::Equal,
            };
            if take {
                *slot = Some(v.clone());
            }
        };
        upd(&mut d96min, &d96, true);
        upd(&mut d96max, &d96, false);
        upd(&mut d64min, &d64, true);
        upd(&mut d64max, &d64, false);
        lines.push(format!("T {p} lp={} hi={h:016x} lo={l:08x} d96={} d64={} {flag}", sq::pwr10to2(p), d96.floor_scaled(16), d64.floor_scaled(16)));
    }
    let rmax = Q::int(2).add(&dmax);
    let summary = format!(
        "S table entries={} exact={exact} ceil={ceil} nonceil={other} d96=[{},{}]/2^16 d64=[{},{}]/2^16 r={}/2^16",
        lines.len(),
        d96min.unwrap().floor_scaled(16),
        d96max.unwrap().floor_scaled(16),
        d64min.unwrap().floor_scaled(16),
        d64max.unwrap().floor_scaled(16),
        rmax.neg().floor_scaled(16).trim_start_matches('-')
    );
    // Lemma W's radius must stay below 5 * 2^-32 (used for the 2^-38 margin).
    if rmax.cmpq(&Q::int(5)) != Ordering::Less {
        fails.push(String::from("table: 2 + max|pm - P| >= 5"));
    }
    TableFacts { lines, summary, dmax, ceil_ok }
}

/// Lemma W at word sizes `w1 > w2`: for every `x`, `pm_hi < 2^w1` (x and
/// pm_hi nonzero), `pm_lo < 2^w2`, `s < w1` and every `delta = j/den` in
/// `[-1, 3]` with `den` in {4, 3, 5, 7} (the real `P = pm - delta`, `pm = pm_hi 2^w2 - pm_lo`, `P > 0`),
/// the code's `u` is `<t / 2^s>` for some `t` with `|t - x P / 2^(w1+w2)| <=
/// (2 + |delta|) 2^-w2`; and if `0 <= delta < 1` and `tau` is an integer, `u`
/// is exactly `<tau / 2^s>`. Returns the number of cases and the failures.
pub fn lemma_w(w1: u32, w2: u32) -> (u64, Vec<String>) {
    let mut fails = Vec::new();
    let mut cases = 0u64;
    let g: i128 = 1i128 << (w1 + w2); // 2^(w1+w2)
    // delta = j / den in [-1, 3]: quarters, and odd denominators so that tau
    // can be an integer while P is not (the exact case with 0 < delta < 1).
    let deltas: Vec<(i128, i128)> =
        [4i128, 3, 5, 7].iter().flat_map(|&den| (-den..=3 * den).map(move |j| (j, den))).filter(|&(j, den)| den == 4 || j % den != 0).collect();
    for x in 1..(1u64 << w1) {
        for pm_hi in 1..(1u64 << w1) {
            for pm_lo in 0..(1u64 << w2) {
                let pm = ((pm_hi as i128) << w2) - pm_lo as i128;
                for s in 0..w1 {
                    let c = sq::uscale_sq(w1, w2, x, pm_hi, pm_lo, s) as i128;
                    for &(j, den) in &deltas {
                        // den * P = den * pm - j > 0.
                        let pd = den * pm - j;
                        if pd <= 0 {
                            continue;
                        }
                        cases += 1;
                        // Everything times den * 2^(w1+w2): tau -> x * pd.
                        let taud = x as i128 * pd;
                        let rd = (2 * den + j.abs()) << w1; // (2 + |delta|) 2^-w2
                        let unit = den * g << s; // one unit of t / 2^s
                        let mut ok = if c & 1 == 0 { (c * unit - taud).abs() <= rd } else { (c - 1) * unit < taud + rd && (c + 1) * unit > taud - rd };
                        // Exact case: P a ceiling (0 <= delta < 1) and tau an
                        // integer K give exactly <K / 2^s>.
                        if j >= 0 && j < den && taud % (den * g) == 0 {
                            let kk = taud / (den * g);
                            let want = (kk >> s) | ((kk & ((1i128 << s) - 1)) != 0) as i128;
                            ok &= c == want;
                        }
                        if !ok && fails.len() < 10 {
                            fails.push(format!("w1={w1} w2={w2} x={x} pm_hi={pm_hi} pm_lo={pm_lo} s={s} delta={j}/{den}: u={c}"));
                        }
                    }
                }
            }
        }
    }
    (cases, fails)
}

/// The P line of one power of ten: the bit lengths that take the normal,
/// capped and zero paths, with that path's premise checked (SQLITE.md §4).
pub fn parse_line(p: i32, fails: &mut Vec<String>) -> String {
    let mut normal = Vec::new();
    let mut capped = Vec::new();
    let mut zero = Vec::new();
    for b in 1..=64u32 {
        let (path, _e, s) = sq::convert2_shape(p as i64, b);
        match path {
            Path::Normal => {
                if s != 8 {
                    fails.push(format!("P {p} b={b}: normal path with s={s}"));
                }
                normal.push(b);
            }
            Path::Capped => {
                if !(9..=63).contains(&s) {
                    fails.push(format!("P {p} b={b}: capped path with s={s}"));
                }
                // y = d * 10^p * 2^1074 < 2^53 - 1 for every b-bit d.
                let y = Q::rb(&Big::pow2(b).sub_u64(1), 1074, p);
                if y.cmpq(&Q::r((1u64 << 53) - 1, 0, 0)) != Ordering::Less {
                    fails.push(format!("P {p} b={b}: capped path reaches 2^53 - 1"));
                }
                capped.push(b);
            }
            Path::Zero => {
                let v = Q::rb(&Big::pow2(b).sub_u64(1), 0, p);
                if v.cmpq(&Q::r(1, -1075, 0)) == Ordering::Greater {
                    fails.push(format!("P {p} b={b}: zero shortcut for a value above 2^-1075"));
                }
                zero.push(b);
            }
            Path::Inf => unreachable!(),
        }
    }
    if !normal.is_empty() {
        // y = x * 10^p * 2^(-11 - lp) in [2^52, 2^54 - 2) for x in [2^63, 2^64).
        let lp = sq::pwr10to2(p);
        let ylo = Q::r(1, 63 - 11 - lp, p);
        let yhi = Q::r(1, 64 - 11 - lp, p);
        if ylo.cmpq(&Q::r(1, 52, 0)) == Ordering::Less || yhi.cmpq(&Q::r((1u64 << 54) - 2, 0, 0)) == Ordering::Greater {
            fails.push(format!("P {p}: normal-path range outside [2^52, 2^54 - 2)"));
        }
    }
    let rng = |v: &Vec<u32>| -> String {
        if v.is_empty() {
            return String::from("-");
        }
        for w in v.windows(2) {
            assert_eq!(w[1], w[0] + 1);
        }
        format!("{}..{}", v[0], v[v.len() - 1])
    };
    format!("P {p} normal={} capped={} zero={}", rng(&normal), rng(&capped), rng(&zero))
}

/// One section of doubles: `x = m * 2^q` for `m` in `[m0, m1)`, decoded by
/// FpDecode as `v = m << shv` with binary exponent `e`.
#[derive(Clone, Copy, Debug)]
pub struct Sec {
    pub tag_raw: u32, // raw exponent, or 0 for subnormals
    pub sub_len: u32, // subnormal bit length L (0 for normal binades)
    pub q: i32,
    pub m0: u64,
    pub m1: u64,
    pub shv: u32,
    pub e: i32,
}

impl Sec {
    pub fn tag(&self) -> String {
        if self.sub_len == 0 { format!("e{}", self.tag_raw) } else { format!("s{}", self.sub_len) }
    }
}

/// The sections: subnormals by bit length, then binades 1..=2046 (all of
/// `[2^52, 2^53)`; the render lines skip the power of two of binades >= 2).
pub fn sections() -> Vec<Sec> {
    let mut v = Vec::new();
    for l in 1..=52u32 {
        let nn = 64 - l;
        v.push(Sec { tag_raw: 0, sub_len: l, q: -1074, m0: 1 << (l - 1), m1: 1 << l, shv: nn, e: -1074 - nn as i32 });
    }
    for r in 1..=2046u32 {
        v.push(Sec { tag_raw: r, sub_len: 0, q: r as i32 - 1075, m0: 1 << 52, m1: 1 << 53, shv: 11, e: r as i32 - 1086 });
    }
    v
}

/// The scaling of one section for `nd` decoded digits.
#[derive(Clone, Debug)]
pub struct Scale {
    pub p: i32,
    pub sh: i32,
    pub p64: u64,
    pub bias2: u64, // 2 * bias: 1 for the rounding n == 18 path, 0 for truncation
    pub nd: i32,
}

pub fn scale(t: &Tables, s: &Sec, nd: i32) -> Scale {
    let p = nd - 1 - sq::pwr2to10(s.e + 63);
    let sh = -(s.e + sq::pwr10to2(p) + 1);
    assert!(sh - 1 >= 0 && sh <= 63);
    Scale { p, sh, p64: sq::power_of_ten(t, p).0, bias2: (nd == 18) as u64, nd }
}

/// `D(m)`, exactly as `sqlite3Fp2Convert10` computes it.
pub fn d_of(s: &Sec, c: &Scale, m: u64) -> u64 {
    let v = m << s.shv;
    let h = ((v as u128 * c.p64 as u128) >> 64) as u64;
    if c.nd == 18 {
        let h = h >> (c.sh - 1);
        (h + ((h << 1) & 2)) >> 1
    } else {
        h >> c.sh
    }
}

/// `V(m) = x * 10^p` per unit of `m`: `2^q * 10^p`.
fn v_coef(s: &Sec, c: &Scale) -> Q {
    Q::r(1, s.q, c.p)
}

/// `V rho(m)` per unit of `m`: `2^shv * P64 / 2^(64 + sh)`.
fn vr_coef(s: &Sec, c: &Scale) -> Q {
    Q::r(c.p64, s.shv as i32 - 64 - c.sh, 0)
}

fn digits(x: u64) -> i32 {
    if x == 0 { 1 } else { x.ilog10() as i32 + 1 }
}

/// Split `[m0, m1)` where `f(m)` (monotone) changes; returns `(a, b, f(a))`.
fn split_monotone(m0: u64, m1: u64, f: impl Fn(u64) -> i32) -> Vec<(u64, u64, i32)> {
    let mut out = Vec::new();
    let mut a = m0;
    while a < m1 {
        let fa = f(a);
        // Largest b in (a, m1] with f(b - 1) == fa.
        let (mut lo, mut hi) = (a, m1 - 1);
        while lo < hi {
            let mid = lo + (hi - lo).div_ceil(2);
            if f(mid) == fa { lo = mid } else { hi = mid - 1 }
        }
        out.push((a, lo + 1, fa));
        a = lo + 1;
    }
    out
}

/// Digit count of `V(m)` (exact).
fn v_digits(vc: &Q, m: u64) -> i32 {
    let v = vc.mul(&Q::int(m)).floor();
    let mut k = 0;
    let mut p = Big::one();
    while p <= v {
        p = p.mul_u64(10);
        k += 1;
    }
    k.max(1)
}

/// The R line(s) of a section: the 17-digit output (before shortening) is in
/// the rounding interval with margin, sub-range by digit count of `D`.
pub fn render_lines(t: &Tables, s: &Sec, fails: &mut Vec<String>) -> Vec<String> {
    let c = scale(t, s, 18);
    let m0 = if s.sub_len == 0 && s.tag_raw >= 2 { s.m0 + 1 } else { s.m0 };
    let vc = v_coef(s, &c);
    let vr = vr_coef(s, &c);
    let rerr = vr.sub(&vc).abs(); // |V rho - V| per unit of m
    let h = Q::r(1, s.q - 1, c.p); // half an ulp, in units of 10^-p
    let need = h.mul(&Q::new(Big::pow2(MARGIN_LOG2 - 1).sub_u64(1), Big::pow2(MARGIN_LOG2 - 1)));
    let mut out = Vec::new();
    for (a, b, nd) in split_monotone(m0, s.m1, |m| digits(d_of(s, &c, m))) {
        let verr = rerr.mul(&Q::int(b - 1));
        let half_u = if nd > 17 { Q::r(5, 0, nd - 18) } else { Q::int(0) };
        let maxerr = half_u.add(&Q::r(1, -1, 0)).add(&verr);
        if maxerr.cmpq(&need) != Ordering::Less {
            fails.push(format!("R {} n={nd}: error bound reaches the margin", s.tag()));
        }
        let slack = h.sub(&maxerr).mul(&Q::new(Big::one(), Big::one())).mul(&Q::new(h.d.clone(), h.n.clone()));
        // iDP >= n (exp >= 0): the `000` branch runs without the zero test.
        // If its round-trip test passes, the 14th digit is 0 and the 15th
        // below 5, so the printed digits are the tested ones: a truncation
        // with a 14th digit >= 1 or a 15th >= 5 is at least 5 * 10^(n-15)
        // below D, more than H + margin away from x.
        let big = if c.p <= 0 && nd >= 17 {
            let gap = Q::r(5, 0, nd - 15).sub(&Q::r(1, -1, 0)).sub(&verr);
            let lim = h.mul(&Q::new(Big::pow2(MARGIN_LOG2 - 1).add_u64(1), Big::pow2(MARGIN_LOG2 - 1)));
            if gap.cmpq(&lim) != Ordering::Greater {
                fails.push(format!("R {} n={nd}: a truncation that prints other digits may pass the round-trip test", s.tag()));
            }
            gap.sub(&h).mul(&Q::new(h.d.clone(), h.n.clone())).floor_scaled(20)
        } else {
            String::from("-")
        };
        out.push(format!("R {} p={} n={nd} m={a:x}..{b:x} slack={} big={big}", s.tag(), c.p, slack.floor_scaled(20)));
    }
    out
}

/// `w`, the exact value of a decimal `(s, d)` as a fraction.
fn dec(s: u64, d: i64) -> Q {
    Q::r(s, 0, d as i32)
}

/// The I line of the power of two of binade `r >= 2`: the whole pipeline
/// and the margin to the lopsided interval `[x - ulp/4, x + ulp/2]`.
pub fn power_line(t: &Tables, r: u32, fails: &mut Vec<String>) -> String {
    let bits = (r as u64) << 52;
    let text = sq::real_to_text(t, bits);
    let a = sq::atof(t, text.as_bytes());
    if a.bits != bits || a.rc <= 0 {
        fails.push(format!("I {r}: {text} reads back as {:#x}", a.bits));
    }
    let (s, d) = a.call.expect("nonzero");
    let w = dec(s, d);
    let x = Q::r(1, r as i32 - 1023, 0);
    let ulp = Q::r(1, r as i32 - 1075, 0);
    let lo = w.sub(&x.sub(&ulp.mul(&Q::r(1, -2, 0)))); // w - (x - ulp/4)
    let hi = x.add(&ulp.mul(&Q::r(1, -1, 0))).sub(&w); // (x + ulp/2) - w
    let margin = ulp.mul(&Q::r(1, -(MARGIN_LOG2 as i32), 0));
    if lo.cmpq(&margin) != Ordering::Greater || hi.cmpq(&margin) != Ordering::Greater {
        fails.push(format!("I {r}: {text} within the margin of the interval's ends"));
    }
    let slack = if lo.mul(&Q::int(2)).cmpq(&hi) == Ordering::Less { lo.mul(&Q::int(4)) } else { hi.mul(&Q::int(2)) };
    format!("I {r} {text} slack={}", slack.mul(&Q::new(ulp.d.clone(), ulp.n.clone())).floor_scaled(20))
}

/// The Z line: every one-digit mantissa in exponent notation reads back as
/// `(10 W, E - 1)`; that call and the round-trip test's `(W, E)` agree.
pub fn z_line(t: &Tables, fails: &mut Vec<String>) -> String {
    let mut n = 0;
    for w in 1..=9u64 {
        for e in -350i64..=350 {
            if (-4..=16).contains(&e) {
                continue;
            }
            n += 1;
            let a = sq::fp10_convert2(t, w, e);
            let b = sq::fp10_convert2(t, 10 * w, e - 1);
            if a != b {
                fails.push(format!("Z {w}e{e}: {a:#x} vs {b:#x}"));
            }
        }
    }
    format!("Z one-digit exponent-notation values={n} agree={n}")
}

/// The K line: for every digit count `n` in 1..=17 and decimal point `iDP` in
/// -330..=320, the `%!.17g` text of a decode reads back (whole string, rc > 0)
/// as `(W * 10^k, iDP - n - k)` with the predicted `k`.
pub fn k_line(fails: &mut Vec<String>) -> String {
    let t = sq::tables();
    let mut n_cls = 0;
    for n in 1..=17usize {
        let digs: Vec<u8> = (0..n).map(|i| b'1' + (i % 9) as u8).collect();
        let w: u64 = core::str::from_utf8(&digs).unwrap().parse().unwrap();
        for idp in -330i32..=320 {
            for neg in [false, true] {
                n_cls += 1;
                let fd = sq::FpDecode { neg, digits: digs.clone(), idp, special: 0 };
                let text = sq::format_g(&fd, 17, true);
                let a = sq::atof(&t, text.as_bytes());
                let exp = idp - 1;
                let k = if exp < -4 || exp > 16 {
                    (n == 1) as i32
                } else if idp >= n as i32 {
                    idp - n as i32 + 1
                } else {
                    0
                };
                let want = (w * 10u64.pow(k as u32), (idp - n as i32 - k) as i64);
                if a.call != Some(want) || a.rc <= 0 || ((a.bits >> 63) == 1) != neg {
                    fails.push(format!("K n={n} iDP={idp}: {text} read as {:?} rc={}", a.call, a.rc));
                }
            }
        }
    }
    format!("K classes={n_cls} digits=1..17 iDP=-330..320 sign=+- ok")
}

/// Count of `m` in `[a, b)` with `floor((A m + B) / M)` summed.
fn fsum(a: u64, b: u64, ca: &Big, cb: &Big, mm: &Big) -> Big {
    // sum over i in [0, b - a) of floor((ca (a + i) + cb) / mm)
    let n = Big::from_u64(b - a);
    floor_sum(&n, mm, ca, &ca.mul_u64(a).add(cb))
}

fn gcd(a: &Big, b: &Big) -> Big {
    let (mut a, mut b) = (a.clone(), b.clone());
    while !b.is_zero() {
        let r = a.rem(&b);
        a = b;
        b = r;
    }
    a
}

/// Multiples of `g` in `[a, b)`.
fn multiples(g: &Big, a: u64, b: u64) -> Big {
    let hi = Big::from_u64(b).add(g).sub_u64(1).div(g); // ceil(b / g)
    let lo = Big::from_u64(a).add(g).sub_u64(1).div(g); // ceil(a / g)
    hi.sub(&lo)
}

/// Mismatches of SQLite's n-digit rounding against the correctly rounded
/// (half-up) n digits in one section, and exact ties at the n-th digit.
pub fn mismatch(t: &Tables, s: &Sec, n: i32, fails: &mut Vec<String>) -> (Big, Big) {
    let nd = if n >= 16 { 18 } else { n + 3 };
    let c = scale(t, s, nd);
    let vc = v_coef(s, &c);
    let vr = vr_coef(s, &c);
    let rho_ge = vr.cmpq(&vc) != Ordering::Less;
    let mut total = Big::zero();
    let mut ties = Big::zero();
    let parts_d = split_monotone(s.m0, s.m1, |m| digits(d_of(s, &c, m)));
    // Refine by V's digit count.
    let mut parts = Vec::new();
    for (a, b, ndd) in parts_d {
        for (a2, b2, nv) in split_monotone(a, b, |m| v_digits(&vc, m)) {
            parts.push((a2, b2, ndd, nv));
        }
    }
    for (a, b, ndd, nv) in parts {
        if ndd <= n || nv <= n {
            fails.push(format!("M {n} {}: digit count {ndd}/{nv} not above n", s.tag()));
            continue;
        }
        if ndd != nv {
            if b - a > 8 {
                fails.push(format!("M {n} {}: long sliver {a}..{b}", s.tag()));
                continue;
            }
            for m in a..b {
                let u_s = 10u64.pow((ndd - n) as u32);
                let dm = d_of(s, &c, m);
                let sql = Big::from_u64((dm + u_s / 2) / u_s * u_s);
                let u_c = Big::pow(10, (nv - n) as u32);
                let v = vc.mul(&Q::int(m));
                let cc = v.add(&Q::big(u_c.clone()).mul(&Q::r(1, -1, 0))).mul(&Q::new(Big::one(), u_c.clone())).floor();
                if sql != cc.mul(&u_c) {
                    total = total.add_u64(1);
                }
            }
            continue;
        }
        let u = Big::pow(10, (ndd - n) as u32);
        // C'(m) = floor((2 m Rn + (bias2 + u) Rd) / (2 u Rd)), Vr = Rn/Rd.
        let cs = fsum(a, b, &vr.n.shl(1), &u.add_u64(c.bias2).mul(&vr.d), &u.mul(&vr.d).shl(1));
        // C(m) = floor((2 m Vn + u Vd) / (2 u Vd)).
        let cc = fsum(a, b, &vc.n.shl(1), &u.mul(&vc.d), &u.mul(&vc.d).shl(1));
        let up = c.bias2 == 1 || rho_ge;
        let diff = if up {
            if cs < cc {
                fails.push(format!("M {n} {}: sign", s.tag()));
                Big::zero()
            } else {
                cs.sub(&cc)
            }
        } else if cc < cs {
            fails.push(format!("M {n} {}: sign", s.tag()));
            Big::zero()
        } else {
            cc.sub(&cs)
        };
        total = total.add(&diff);
        // Ties: 2V/u an odd integer.
        let den = u.mul(&vc.d);
        let g1 = den.div(&gcd(&den, &vc.n.shl(1)));
        let g2 = den.div(&gcd(&den, &vc.n));
        ties = ties.add(&multiples(&g1, a, b).sub(&multiples(&g2, a, b)));
    }
    (total, ties)
}

/// Doubles of a section whose correctly rounded (half-up) 15 digits read back
/// as themselves under round-to-nearest-even.
pub fn roundtrip15(t: &Tables, s: &Sec, fails: &mut Vec<String>) -> Big {
    let c = scale(t, s, 18);
    let vc = v_coef(s, &c);
    let h = Q::r(1, s.q - 1, c.p);
    let lopsided = s.sub_len == 0 && s.tag_raw >= 2;
    let m0 = if lopsided { s.m0 + 1 } else { s.m0 };
    let mut count = Big::zero();
    if lopsided {
        // The power of two: interval [x - ulp/4, x + ulp/2], both ends included
        // (its significand is even).
        let m = s.m0;
        let v = vc.mul(&Q::int(m));
        let nv = v_digits(&vc, m);
        let u = Q::big(Big::pow(10, (nv - 15) as u32));
        let w = v.add(&u.mul(&Q::r(1, -1, 0))).mul(&Q::new(u.d.clone(), u.n.clone())).floor();
        let wq = Q::big(w).mul(&u);
        let dlt = wq.sub(&v);
        let ok = if dlt.is_neg() { dlt.abs().cmpq(&h.mul(&Q::r(1, -1, 0))) != Ordering::Greater } else { dlt.cmpq(&h) != Ordering::Greater };
        if ok {
            count = count.add_u64(1);
        }
    }
    for (a, b, nv) in split_monotone(m0, s.m1, |m| v_digits(&vc, m)) {
        if nv <= 15 {
            fails.push(format!("F {}: V has {nv} digits", s.tag()));
            continue;
        }
        let u = Big::pow(10, (nv - 15) as u32);
        // r = (V + u/2) mod u, scaled by K = 2 Vd Hd: R = (A m + B) mod M.
        let k = vc.d.shl(1).mul(&h.d);
        let am = vc.n.shl(1).mul(&h.d);
        let bm = u.mul(&vc.d).mul(&h.d);
        let mm = u.mul(&k);
        // |u/2 - r| < H  <=>  R in (u Vd Hd - 2 Vd Hn, u Vd Hd + 2 Vd Hn).
        let center = u.mul(&vc.d).mul(&h.d);
        let rad = vc.d.shl(1).mul(&h.n);
        if rad >= center {
            // H >= u/2: every value of the section reads back.
            count = count.add_u64(b - a);
            continue;
        }
        let lo = center.sub(&rad).add_u64(1);
        let hi = center.add(&rad).sub_u64(1);
        let x0 = Big::from_u64(a);
        let x1 = Big::from_u64(b - 1);
        // count_mod_window counts (A x) mod M; shift B into a translation.
        let cnt = count_affine(&am, &bm, &mm, &x0, &x1, &lo, &hi);
        count = count.add(&cnt);
        // Ties |u/2 - r| = H exactly: read back only for an even significand.
        for edge in [center.sub(&rad), center.add(&rad)] {
            let e2 = Big::from_u64(a).add_u64(1).shr(1); // first j with 2j >= a
            let e3 = Big::from_u64(b - 1).shr(1); // last j with 2j <= b - 1
            if e2 <= e3 {
                count = count.add(&count_affine(&am.shl(1), &bm, &mm, &e2, &e3, &edge, &edge));
            }
        }
    }
    count
}

/// Number of x in [x0, x1] with (a x + b) mod m in [lo, hi] (0 <= lo <= hi < m).
fn count_affine(a: &Big, b: &Big, m: &Big, x0: &Big, x1: &Big, lo: &Big, hi: &Big) -> Big {
    // (a x + b) mod m in [lo, hi]  <=>  (a x) mod m in [lo - b, hi - b] (mod m).
    let br = b.rem(m);
    let shift = |v: &Big| -> Big { v.add(m).sub(&br).rem(m) };
    let (l, h) = (shift(lo), shift(hi));
    if l <= h {
        count_mod_window(a, m, x0, x1, &l, &h)
    } else {
        count_mod_window(a, m, x0, x1, &l, &m.sub_u64(1)).add(&count_mod_window(a, m, x0, x1, &Big::zero(), &h))
    }
}

/// Assemble the certificate text from per-section results.
pub fn header() -> String {
    String::from(
        "# floatproof certificate: SQLite 3.55.0 REAL <-> TEXT (SQLITE.md)\n\
         # sqlite3.c sha256 d16663a4682aed21b2e595c68d94758b94c1efba655636093cf18f12b4c1df5a\n\
         # Every line is a fact re-derived by `floatproof sqlite-cert check` and tools/check_sqlite.py.\n",
    )
}

#[cfg(feature = "std")]
mod run {
    use super::*;
    use std::eprintln;
    use std::println;
    use std::string::ToString;
    use std::time::Instant;

    fn threads() -> usize {
        std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4)
    }

    fn par<T: Send, R: Send>(jobs: Vec<T>, work: impl Fn(T) -> R + Sync) -> Vec<R> {
        let n = jobs.len();
        let slots: Vec<std::sync::Mutex<Option<R>>> = (0..n).map(|_| std::sync::Mutex::new(None)).collect();
        let queue = std::sync::Mutex::new(jobs.into_iter().enumerate().collect::<Vec<_>>());
        std::thread::scope(|sc| {
            for _ in 0..threads() {
                sc.spawn(|| {
                    loop {
                        let job = queue.lock().unwrap().pop();
                        let Some((i, j)) = job else { break };
                        let r = work(j);
                        *slots[i].lock().unwrap() = Some(r);
                    }
                });
            }
        });
        slots.into_iter().map(|m| m.into_inner().unwrap().unwrap()).collect()
    }

    /// Derive the certificate: (text, failures).
    /// `ns`: digit counts whose rounding mismatches are counted (none in the
    /// certificate; `counts` prints them).
    pub fn derive(t: &Tables, ns: &[i32]) -> (String, Vec<String>, Vec<(i32, Big, Big)>) {
        let mut fails = Vec::new();
        let mut text = header();
        let tf = table_facts(t, &mut fails);
        for l in &tf.lines {
            text.push_str(l);
            text.push('\n');
        }
        text.push_str(&tf.summary);
        text.push('\n');
        // Exact cases (SQLITE.md §4, §5): every p at which d * 10^p can be a
        // tie (-4..=23), the shortened integer path (0..=16 and -1), all exact
        // or ceilings.
        for p in -4..=27 {
            if !tf.ceil_ok[idx(p)] {
                fails.push(format!("table: p={p} is not exact or a ceiling"));
            }
        }
        for p in sq::POWERSOF10_FIRST..=sq::POWERSOF10_LAST {
            text.push_str(&parse_line(p, &mut fails));
            text.push('\n');
        }
        // Shortcuts outside the table range.
        if Q::r(u64::MAX, 0, -349).cmpq(&Q::r(1, -1075, 0)) == Ordering::Greater {
            fails.push(String::from("P below: (2^64-1) 10^-349 > 2^-1075"));
        }
        if Q::r(1, 0, 348).cmpq(&Q::r((1 << 53) - 1, 971, 0).add(&Q::r(1, 970, 0))) != Ordering::Greater {
            fails.push(String::from("P above: 10^348 does not round to infinity"));
        }
        text.push_str("P <-348 zero: (2^64-1)*10^-349 <= 2^-1075\nP >347 inf: 10^348 > MAX + ulp/2\n");
        let secs = sections();
        let r = par(secs.clone(), |s| {
            let mut f = Vec::new();
            let l = render_lines(t, &s, &mut f);
            (l, f)
        });
        let mut nr = 0;
        let mut min_slack: Option<i128> = None;
        for (ls, f) in r {
            fails.extend(f);
            for l in ls {
                nr += 1;
                let sl: i128 = l.split("slack=").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap_or(i128::MIN);
                min_slack = Some(min_slack.map_or(sl, |m: i128| m.min(sl)));
                text.push_str(&l);
                text.push('\n');
            }
        }
        let pw = par((2..=2046u32).collect(), |r| {
            let mut f = Vec::new();
            let l = power_line(t, r, &mut f);
            (l, f)
        });
        for (l, f) in pw {
            fails.extend(f);
            text.push_str(&l);
            text.push('\n');
        }
        text.push_str(&z_line(t, &mut fails));
        text.push('\n');
        text.push_str(&k_line(&mut fails));
        text.push('\n');
        let jobs: Vec<(i32, Sec)> = ns.iter().flat_map(|&n| secs.iter().map(move |s| (n, *s))).collect();
        let mm = par(jobs.clone(), |(n, s)| {
            let mut f = Vec::new();
            let r = mismatch(t, &s, n, &mut f);
            (r, f)
        });
        let mut totals: Vec<(i32, Big, Big)> = ns.iter().map(|&n| (n, Big::zero(), Big::zero())).collect();
        for ((n, _s), ((c, ti), f)) in jobs.iter().zip(mm) {
            fails.extend(f);
            let slot = totals.iter_mut().find(|x| x.0 == *n).unwrap();
            slot.1 = slot.1.add(&c);
            slot.2 = slot.2.add(&ti);
        }
        let finite = (2046u64 << 52) + (1u64 << 52) - 1;
        let f15 = par(secs.clone(), |s| {
            let mut f = Vec::new();
            let r = roundtrip15(t, &s, &mut f);
            (r, f)
        });
        let mut c15 = Big::zero();
        for (c, f) in f15 {
            fails.extend(f);
            c15 = c15.add(&c);
        }
        text.push_str(&format!("F digits=15 roundtrip={c15} doubles={finite}\n"));
        text.push_str(&format!("S roundtrip render_sections={nr} min_slack={}/2^20 powers_of_two=2045 failures={}\n", min_slack.unwrap_or(0), fails.len()));
        (text, fails, totals)
    }

    fn report(fails: &[String], what: &str) -> bool {
        for f in fails.iter().take(10) {
            eprintln!("  {what}: {f}");
        }
        fails.is_empty()
    }

    pub fn lemma_gate() -> bool {
        let t0 = Instant::now();
        let sizes: Vec<(u32, u32)> = vec![(3, 2), (4, 2), (4, 3), (5, 2), (5, 3), (5, 4), (6, 2), (6, 3), (6, 4), (6, 5), (7, 3), (7, 4)];
        let res = par(sizes, |(a, b)| lemma_w(a, b));
        let cases: u64 = res.iter().map(|r| r.0).sum();
        let fails: Vec<String> = res.into_iter().flat_map(|r| r.1).collect();
        let ok = report(&fails, "lemma W");
        if ok {
            println!("gate: lemma W holds at word sizes (w1, w2) up to (7, 4) ({cases} cases, {:.1} s)", t0.elapsed().as_secs_f64());
        }
        ok
    }

    pub fn run(args: &[String]) -> bool {
        let dir = args.get(1).map(|s| s.as_str()).unwrap_or("proofs");
        let t = sq::tables();
        match args[0].as_str() {
            "gen" | "check" => {
                let t0 = Instant::now();
                let (text, fails, _) = derive(&t, &[]);
                if !report(&fails, "sqlite cert") {
                    return false;
                }
                let path = format!("{dir}/sqlite_f64.cert");
                if args[0] == "gen" {
                    std::fs::write(&path, &text).expect("write certificate");
                    println!("wrote {path} ({:.1} s)", t0.elapsed().as_secs_f64());
                    return true;
                }
                match std::fs::read_to_string(&path) {
                    Ok(stored) if stored == text => {
                        println!("gate: sqlite_f64.cert re-derived byte for byte ({}, {:.1} s)", text.lines().last().unwrap_or(""), t0.elapsed().as_secs_f64());
                    }
                    _ => {
                        eprintln!("{path}: differs from the derivation");
                        return false;
                    }
                }
                lemma_gate() && cross_gate(&t)
            }
            "counts" => {
                let ns: Vec<i32> = (1..=17).collect();
                let (_, fails, totals) = derive(&t, &ns);
                report(&fails, "sqlite cert");
                let finite = (2046u64 << 52) + (1u64 << 52) - 1;
                for (n, c, ti) in totals {
                    println!("n={n} doubles={finite} mismatch={c} ties={ti}");
                }
                fails.is_empty()
            }
            "mutate" => mutate(dir),
            "render-digest" => {
                let n: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1_000_000);
                let seed: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
                let (h, fails, short) = render_digest(&t, n, seed);
                println!("render n={n} fnv={h:016x} roundtrip_failures={fails} at_most_15_digits={short}");
                fails == 0
            }
            "parse-digest" => {
                let n: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1_000_000);
                let seed: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
                let (h, dis) = parse_digest(&t, n, seed);
                println!("parse n={n} fnv={h:016x} std_disagree={dis}");
                true
            }
            "values" => {
                // Lines for the C harness (`harness lines`): every R-line
                // endpoint and power of two (R), the Z and K strings (P), and
                // the text of every R value read back (P).
                let mut fails = Vec::new();
                for s in sections() {
                    for l in render_lines(&t, &s, &mut fails) {
                        let rng = l.split("m=").nth(1).unwrap().split(' ').next().unwrap();
                        let (a, b) = rng.split_once("..").unwrap();
                        let a = u64::from_str_radix(a, 16).unwrap();
                        let b = u64::from_str_radix(b, 16).unwrap();
                        for m in [a, b - 1] {
                            let bits = if s.sub_len == 0 { ((s.tag_raw as u64) << 52) | (m - (1 << 52)) } else { m };
                            println!("R {bits:016x}");
                            println!("P {}", sq::real_to_text(&t, bits));
                            println!("R {:016x}", bits | 1 << 63);
                        }
                    }
                }
                for r in 1..=2046u64 {
                    println!("R {:016x}", r << 52);
                }
                for w in 1..=9u64 {
                    for e in -350i64..=350 {
                        println!("P {w}e{e}");
                        println!("P {}e{}", 10 * w, e - 1);
                    }
                }
                for n in 1..=17usize {
                    let digs: Vec<u8> = (0..n).map(|i| b'1' + (i % 9) as u8).collect();
                    for idp in -330i32..=320 {
                        let fd = sq::FpDecode { neg: idp % 2 == 0, digits: digs.clone(), idp, special: 0 };
                        println!("P {}", sq::format_g(&fd, 17, true));
                    }
                }
                for x in ["0.0", "-0.0", "Inf", "-Inf", "inf", "1e999", "-1e999", "1e-999", " 1.5 ", "1.5x", "", ".", "1e", "1e+", "-"] {
                    println!("P {x}");
                }
                for b in [0u64, 1 << 63, sq::INF_BITS, sq::INF_BITS | 1 << 63, 0x7ff8_0000_0000_0000] {
                    println!("R {b:016x}");
                }
                fails.is_empty()
            }
            "lines" => {
                // The model's answers to `harness lines` input on stdin.
                use std::io::BufRead;
                for line in std::io::stdin().lock().lines() {
                    let line = line.unwrap();
                    if let Some(h) = line.strip_prefix("R ") {
                        let b = u64::from_str_radix(h, 16).unwrap();
                        if f64::from_bits(b).is_nan() {
                            // sqlite3_bind_double() stores NaN as NULL.
                            println!("NULL");
                        } else {
                            println!("{}", sq::real_to_text(&t, b));
                        }
                    } else if let Some(x) = line.strip_prefix("P ") {
                        let a = sq::atof(&t, x.as_bytes());
                        println!("{:016x} {}", a.bits, a.rc);
                    } else if line == "P" {
                        let a = sq::atof(&t, b"");
                        println!("{:016x} {}", a.bits, a.rc);
                    }
                }
                true
            }
            _ => false,
        }
    }

    fn xs(s: &mut u64) -> u64 {
        *s ^= *s << 13;
        *s ^= *s >> 7;
        *s ^= *s << 17;
        *s
    }

    fn fnv(mut h: u64, b: &[u8]) -> u64 {
        for &c in b {
            h ^= c as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        h
    }

    /// The model's side of `harness render N SEED`: FNV-1a over the `%!.17g`
    /// texts of N random finite bit patterns, round-trip failures (other than
    /// -0.0) and how many texts have at most 15 significant digits.
    pub fn render_digest(t: &Tables, n: u64, seed: u64) -> (u64, u64, u64) {
        let mut s = seed;
        let mut h = 0xcbf29ce484222325u64;
        let (mut done, mut fails, mut short) = (0u64, 0u64, 0u64);
        while done < n {
            let b = xs(&mut s);
            if (b >> 52) & 0x7ff == 0x7ff {
                continue;
            }
            done += 1;
            let text = sq::real_to_text(t, b);
            h = fnv(h, text.as_bytes());
            h = fnv(h, b"\n");
            let back = sq::atof(t, text.as_bytes()).bits;
            if back != b && !(b == 1 << 63 && back == 0) {
                fails += 1;
            }
            let sig = sq::fp_decode(t, b, 17, 20).digits.len();
            if sig <= 15 {
                short += 1;
            }
        }
        (h, fails, short)
    }

    /// The model's side of `harness parse N SEED` (std's correctly rounded
    /// parser in place of strtod).
    pub fn parse_digest(t: &Tables, n: u64, seed: u64) -> (u64, u64) {
        let mut s = seed;
        let mut h = 0xcbf29ce484222325u64;
        let mut dis = 0;
        for _ in 0..n {
            let r = xs(&mut s);
            let k = 1 + (r % 19) as u32;
            let d = xs(&mut s) % 10u64.pow(k);
            let e = (xs(&mut s) % 700) as i64 - 360;
            let text = format!("{d}e{e}");
            let b = sq::atof(t, text.as_bytes()).bits;
            h = fnv(h, &b.to_le_bytes());
            if text.parse::<f64>().unwrap().to_bits() != b {
                dis += 1;
            }
        }
        (h, dis)
    }

    /// Exact rounding midpoints between doubles that a decimal of at most 19
    /// digits can write (integers in [2^53, 2^64)), each as "M", "M.0" and
    /// "M0e-1", and their neighbours: the model must parse every one as std.
    pub fn midpoint_parse(t: &Tables, per: u64, seed: u64) -> (u64, u64) {
        let mut s = seed;
        let (mut n, mut bad) = (0u64, 0u64);
        for q in 1..=11u32 {
            // Integers in [2^(52+q), 2^(53+q)) have ulp 2^q; midpoints are odd
            // multiples of 2^(q-1).
            for _ in 0..per {
                let k = (1u64 << 52) + (xs(&mut s) & ((1u64 << 52) - 1));
                let m = (k << q) + (1u64 << (q - 1));
                for d in [m - 1, m, m + 1] {
                    if d > 1_844_674_407_370_955_159 {
                        continue;
                    }
                    for text in [format!("{d}"), format!("{d}.0"), format!("{d}0e-1")] {
                        n += 1;
                        let b = sq::atof(t, text.as_bytes()).bits;
                        if text.parse::<f64>().unwrap().to_bits() != b {
                            bad += 1;
                        }
                    }
                }
            }
        }
        (n, bad)
    }

    /// Cross-checks independent of the certificate text: the model's round
    /// trip on random doubles and on the corpus, and its parser against std on
    /// random decimals (no disagreement expected off the windows).
    pub fn cross_gate(t: &Tables) -> bool {
        let t0 = Instant::now();
        let r = par((0..threads() as u64).collect(), |k| render_digest(t, 250_000, 1000 + k));
        let fails: u64 = r.iter().map(|x| x.1).sum();
        let p = par((0..threads() as u64).collect(), |k| parse_digest(t, 250_000, 2000 + k));
        let dis: u64 = p.iter().map(|x| x.1).sum();
        let (nm, bm) = midpoint_parse(t, 20_000, 3);
        if fails != 0 || dis != 0 || bm != 0 {
            eprintln!("  sqlite cross-checks: {fails} round-trip failures, {dis} parse disagreements with std, {bm} exact-midpoint misparses");
            return false;
        }
        println!(
            "gate: SQLite model round-trips {} random doubles and parses {} random decimals and {nm} exact midpoints as std does ({:.1} s)",
            250_000 * threads() as u64,
            250_000 * threads() as u64,
            t0.elapsed().as_secs_f64()
        );
        true
    }

    /// Each injected defect must be rejected by the certificate, the lemma or
    /// the cross-checks.
    pub fn mutate(dir: &str) -> bool {
        let stored = std::fs::read_to_string(format!("{dir}/sqlite_f64.cert")).unwrap_or_default();
        let mut all = true;
        for (i, name) in sq::MUTATIONS.iter().enumerate() {
            sq::MUTATION.store(i as u8 + 1, std::sync::atomic::Ordering::Relaxed);
            let t = sq::tables();
            let res = std::panic::catch_unwind(|| {
                let (text, fails, _) = derive(&t, &[]);
                let cert = !fails.is_empty() || text != stored;
                let lemma = {
                    let (_, f) = lemma_w(5, 3);
                    !f.is_empty()
                };
                let cross = render_digest(&t, 20_000, 7).1 != 0 || parse_digest(&t, 20_000, 7).1 != 0 || midpoint_parse(&t, 2_000, 3).1 != 0;
                (cert, lemma, cross)
            });
            let (cert, lemma, cross) = res.unwrap_or((true, false, false));
            let caught = cert || lemma || cross;
            println!(
                "mutation {}: {name}: {} (certificate {}, lemma {}, cross-checks {})",
                i + 1,
                if caught { "rejected" } else { "NOT REJECTED" },
                if cert { "x" } else { "-" },
                if lemma { "x" } else { "-" },
                if cross { "x" } else { "-" }
            );
            all &= caught;
        }
        sq::MUTATION.store(0, std::sync::atomic::Ordering::Relaxed);
        if all {
            println!("gate: all {} injected SQLite-model defects rejected", sq::MUTATIONS.len());
        }
        let _ = "".to_string();
        all
    }
}

#[cfg(feature = "std")]
pub use run::*;

#[cfg(test)]
mod tests {
    use super::*;

    /// SQLite's n-digit value and the correctly rounded (half-up) one, as
    /// fractions, by brute force through the model and big integers.
    fn brute(t: &Tables, bits: u64, n: i32) -> (Q, Q, bool) {
        let fd = sq::fp_decode_opt(t, bits, n, 20, false);
        let w: u64 = core::str::from_utf8(&fd.digits).unwrap().parse().unwrap();
        let sql = Q::r(w, 0, fd.idp - fd.digits.len() as i32);
        let x = f64::from_bits(bits);
        let (m, q) = {
            let raw = (bits >> 52) as i32;
            let f = bits & ((1 << 52) - 1);
            if raw == 0 { (f, -1074) } else { (f | 1 << 52, raw - 1075) }
        };
        let xq = Q::r(m, q, 0);
        // Decimal exponent k with 10^k <= x < 10^(k+1).
        let mut k = x.log10().floor() as i32;
        while Q::r(1, 0, k).cmpq(&xq) == Ordering::Greater {
            k -= 1;
        }
        while Q::r(1, 0, k + 1).cmpq(&xq) != Ordering::Greater {
            k += 1;
        }
        let unit = Q::r(1, 0, k - n + 1);
        let c = xq.mul(&Q::new(unit.d.clone(), unit.n.clone())).add(&Q::r(1, -1, 0));
        let tie = c.floor().mul(&c.d) == c.n;
        let corr = Q::big(c.floor()).mul(&unit);
        (sql, corr, tie)
    }

    #[test]
    fn mismatch_counts_match_brute_force() {
        let t = sq::tables();
        let secs = sections();
        let picks = [0usize, 10, 51, 52, 60, 52 + 1000, 52 + 1022, 52 + 1060, 52 + 1100, 52 + 2045];
        for &i in &picks {
            let s0 = secs[i];
            let width = (s0.m1 - s0.m0).min(1 << 12);
            for start in [s0.m0, s0.m1 - width] {
                let s = Sec { m0: start, m1: start + width, ..s0 };
                for n in [1, 4, 13, 14, 15, 16, 17] {
                    let mut f = Vec::new();
                    let (cnt, ties) = mismatch(&t, &s, n, &mut f);
                    assert!(f.is_empty(), "{f:?}");
                    let (mut bc, mut bt) = (0u64, 0u64);
                    for m in s.m0..s.m1 {
                        let bits = if s.sub_len == 0 { ((s.tag_raw as u64) << 52) | (m - (1 << 52)) } else { m };
                        let (a, b, tie) = brute(&t, bits, n);
                        if a.cmpq(&b) != Ordering::Equal {
                            bc += 1;
                        }
                        if tie {
                            bt += 1;
                        }
                    }
                    assert_eq!((cnt, ties), (Big::from_u64(bc), Big::from_u64(bt)), "{} n={n} m={:x}..", s.tag(), s.m0);
                }
            }
        }
    }

    #[test]
    fn roundtrip15_matches_brute_force() {
        let t = sq::tables();
        let secs = sections();
        for &i in &[0usize, 30, 51, 52, 53, 52 + 900, 52 + 1022, 52 + 1100, 52 + 2045] {
            let s0 = secs[i];
            let width = (s0.m1 - s0.m0).min(1 << 11);
            let s = Sec { m1: s0.m0 + width, ..s0 };
            let mut f = Vec::new();
            let got = roundtrip15(&t, &s, &mut f);
            assert!(f.is_empty());
            let mut want = 0u64;
            for m in s.m0..s.m1 {
                let bits = if s.sub_len == 0 { ((s.tag_raw as u64) << 52) | (m - (1 << 52)) } else { m };
                let (_, w, _) = brute(&t, bits, 15);
                // Correctly rounded parse of w (std is correctly rounded).
                let wn = w.n.div(&w.d.clone());
                let back: f64 = if w.d == Big::one() {
                    format!("{wn}").parse().unwrap()
                } else {
                    // w = n / d with d a power of 10: print as n e -k.
                    let k = (0..400)
                        .find(|&k| {
                            Big::pow(10, k) == w.d.clone() || Big::pow(10, k).rem(&w.d).is_zero() && Big::pow(10, k).div(&w.d).mul(&w.d) == Big::pow(10, k)
                        })
                        .unwrap();
                    let scaled = w.n.mul(&Big::pow(10, k).div(&w.d));
                    format!("{scaled}e-{k}").parse().unwrap()
                };
                if back.to_bits() == bits {
                    want += 1;
                }
            }
            assert_eq!(got, Big::from_u64(want), "{}", s.tag());
        }
    }

    #[test]
    fn lemma_w_small() {
        for (a, b) in [(3, 2), (4, 2), (4, 3), (5, 3)] {
            let (n, f) = lemma_w(a, b);
            assert!(n > 0 && f.is_empty(), "{f:?}");
        }
    }
}
