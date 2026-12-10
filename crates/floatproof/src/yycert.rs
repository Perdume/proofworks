//! Per-exponent certificates that the yy models of [`crate::yy`] produce the
//! shortest round-trip decimal for every finite nonzero input.
//!
//! The method is the one of [`crate::cert`] (PROOF.md sections 2-4) with one
//! change of unit and one addition:
//!
//! * **Unit.** yy's fast path reads `Q = s_hi * 2^f + s_lo = floor(sig * M /
//!   2^S)` with `s_hi` counting units of `10^k` (`10^k <= 2^e < 10^(k+1)`),
//!   and decides from `s_hi % 10` and `s_lo` only. So the position inside the
//!   coarse step `10^(k+1)` is `R = Q mod U` with `U = 10 * 2^f`, and the
//!   exact counterpart is `x = sig * 2^e / 10^(k+1) * U mod U`. All cuts,
//!   gaps and windows are positions in `[0, U]`.
//! * **Fallback.** Where the fast path gives up (`s_lo == 2^(f-1)`,
//!   `half_ulp == c`, `t0 - t1 <= 1`) yyjson runs Schubfach. Those positions
//!   are three small sets of `R`; every significand whose `x` comes within
//!   `RADIUS` of them is in a window and is checked one by one with the whole
//!   model. In a residue class (where windows hold too many significands) the
//!   Schubfach state is shown constant over the class from its two ends, see
//!   [`fallback_state`]. yy_double.c's full path is a function of `R` and the
//!   parity; its positions get the same windows, and residue classes evaluate
//!   it like the fast path.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use crate::bigint::{Big, count_mod_window, solve_mod_window};
use crate::cert::{Frac, LIMIT, LIMIT_RESIDUES, Outcome, RADIUS, Section, inv_mod, spec_outcome};
use crate::reference::{Decimal, ratio, shortest};
use crate::yy::{self, Fast, FastOut, Target};

/// The specification's outcome as a count of `10^k` above `10 * n`.
fn spec_value(x: &Frac, delta: &Frac, unit: &Big, even: bool) -> i64 {
    match spec_outcome(x, delta, unit, even) {
        Outcome::Coarse(c) => 10 * c,
        Outcome::Fine(f) => f,
    }
}

/// The fast (and, for yy_double.c, full) path's outcome at position `r`
/// (`s_hi % 10 = r >> f`, `s_lo = r mod 2^f`), as a count of `10^k` above
/// `10 * (n + w)`, or None where yyjson falls back to Schubfach.
fn model_value(fast: &Fast, r: &Big, even: bool, w: i64) -> (Option<i64>, char) {
    let f = fast.target.frac_bits();
    let modulo = r.shr(f).to_u64().unwrap();
    let s_lo = r.low_bits(f).to_u64().unwrap();
    let (out, path) = match fast.target {
        Target::YyjsonF64 | Target::YyjsonF32 => (yy::fast_decide(f, modulo, s_lo, fast.half_ulp), 'f'),
        Target::YyF64 => match yy::fast_decide(f, modulo, s_lo, fast.half_ulp) {
            FastOut::Break => (yy::yy_full_decide(modulo, s_lo, fast.half_ulp, even, fast.k), 'y'),
            o => (o, 'f'),
        },
    };
    let v = match out {
        FastOut::Break => return (None, 's'),
        FastOut::Trim { up } => 10 * up as i64,
        FastOut::Digit(d) => d as i64,
    };
    (Some(10 * w + v), path)
}

/// The fast path alone at position `r` (None where it gives up).
fn fast_value(fast: &Fast, r: &Big) -> Option<i64> {
    let f = fast.target.frac_bits();
    let modulo = r.shr(f).to_u64().unwrap();
    let s_lo = r.low_bits(f).to_u64().unwrap();
    match yy::fast_decide(f, modulo, s_lo, fast.half_ulp) {
        FastOut::Break => None,
        FastOut::Trim { up } => Some(10 * up as i64),
        FastOut::Digit(d) => Some(d as i64),
    }
}

/// The bit pattern of significand `sig` in section `raw` (`sub`: raw 0).
fn bits_of(target: Target, raw: i32, sig: u64, sub: bool) -> u64 {
    let sb = target.sig_bits();
    if sub { sig } else { ((raw as u64) << sb) | (sig - (1 << sb)) }
}

/// The model's decimal for one bit pattern, and a defect note if its
/// significand is zero.
fn model_decimal(target: Target, bits: u64) -> (Decimal, Option<&'static str>) {
    let (d, e) = yy::to_decimal(target, bits);
    if d == 0 {
        return (Decimal { digits: 0, exp: 0 }, Some("zero significand"));
    }
    (Decimal { digits: d, exp: e }.normalized(), None)
}

/// Schubfach's state for one regular significand of yyjson, relative to the
/// exact coarse index `n = floor(sig * N / D)`: for each of `vbl`, `vb`, `vbr`
/// the high part minus `40 * (n - 1)` and the sticky bit. yyjson's result
/// minus `10 * (n - 1)` is a function of this state and the parity (all its
/// comparisons are against multiples of 4 and 40 taken from `vb`, so a shift
/// by `40` moves everything together), and over a residue class `sig = first +
/// j*D` each part moves linearly in `j`, so equal states at the two ends of a
/// class (per parity) mean the same state for every member.
pub fn fallback_state(fast: &Fast, sig: u64, nn: &Big, dd: &Big) -> Option<Vec<(Big, bool)>> {
    let (a, b) = if fast.target.is_f32() { (64u32, 32u32) } else { (128, 64) };
    let (hi, lo) = ((fast.pow10 >> 64) as u64, fast.pow10 as u64);
    let no_plus_one = yy::MUTATION.load(core::sync::atomic::Ordering::Relaxed) == yy::MUTATION_SCHUBFACH_FLOOR;
    let p = if fast.target.is_f32() {
        Big::from_u64(if no_plus_one { hi } else { hi.wrapping_add(1) })
    } else {
        Big::from_u128(((hi as u128) << 64) | if no_plus_one { lo } else { lo.wrapping_add(1) } as u128)
    };
    let h1 = (fast.h + 1) as u32;
    let n = Big::from_u64(sig).mul(nn).div(dd);
    if n.is_zero() {
        return None;
    }
    let base = n.sub_u64(1).mul_u64(40).shl(a);
    let mut out = Vec::new();
    let min = if yy::MUTATION.load(core::sync::atomic::Ordering::Relaxed) == yy::MUTATION_SCHUBFACH_STICKY { Big::zero() } else { Big::one() };
    for cx in [4 * sig - 2, 4 * sig, 4 * sig + 2] {
        let full = Big::from_u64(cx).shl(h1).mul(&p);
        if full < base {
            return None;
        }
        let rel = full.sub(&base);
        let sticky = rel.shr(b).low_bits(a - b) > min;
        out.push((rel.shr(a), sticky));
    }
    Some(out)
}

/// Derive the certificate lines for `raw_exp` and significands `[s_lo, s_hi]`.
pub fn section(target: Target, raw_exp: i32, s_lo: u64, s_hi: u64, tag: &str) -> Section {
    let sub = tag == "sub";
    let f = target.frac_bits();
    let unit = Big::from_u64(10).shl(f);
    let e = raw_exp - target.exp_offset();
    let fast = Fast::new(target, e);
    let k = fast.k;
    let hu = fast.half_ulp;
    let mut failures = Vec::new();

    // Preconditions: 10^k <= 2^e < 10^(k+1); the shifted significand and
    // t1 = c + half_ulp stay inside their machine words.
    let (pn, pd) = ratio(&Big::one(), e, 0);
    let (ln, ld) = ratio(&Big::one(), 0, k);
    let (hn, hd) = ratio(&Big::one(), 0, k + 1);
    if !(ln.mul(&pd) <= pn.mul(&ld) && pn.mul(&hd) < hn.mul(&pd)) {
        failures.push(format!("raw {raw_exp}: 10^{k} <= 2^{e} < 10^{} fails", k + 1));
    }
    let word_ok = (s_hi as u128) << (fast.h + 1) < 1u128 << if target.is_f32() { 32 } else { 64 } && (hu as u128) < 6u128 << (f - 4);
    if !word_ok {
        failures.push(format!("raw {raw_exp}: shifted significand or half_ulp out of range"));
    }

    // 2^e / 10^(k+1) = N / D, reduced.
    let a2 = e - (k + 1);
    let a5 = -(k + 1);
    let mut nn = Big::one();
    let mut dd = Big::one();
    if a2 >= 0 {
        nn = nn.shl(a2 as u32)
    } else {
        dd = dd.shl((-a2) as u32)
    }
    if a5 >= 0 {
        nn = nn.mul(&Big::pow(5, a5 as u32))
    } else {
        dd = dd.mul(&Big::pow(5, (-a5) as u32))
    }
    // Model: Q = floor(sig * M / 2^S); exact: Y = sig * U * N / D.
    let (m128, s) = fast.multiplier();
    let m = Big::from_u128(m128);
    let a = nn.mul(&unit).shl(s);
    let b = m.mul(&dd);
    let kden = dd.shl(s);
    let (kneg, kabs) = if a >= b { (false, a.sub(&b)) } else { (true, b.sub(&a)) };
    let dmax = kabs.mul_u64(s_hi);
    if dmax >= kden || !word_ok {
        failures.push(format!("raw {raw_exp}: |s_max * kappa| >= 1"));
        let text = format!("E {tag} e={e} k={k} h={} UNBOUNDED\n", fast.h);
        return Section { text, failures, sigs: 0, classes: 0, class_sigs: Big::zero(), gaps: 0 };
    }
    let margin = if kabs.is_zero() { String::from("exact") } else { format!("{}", kden.bits() as i64 - dmax.bits() as i64) };

    // delta = U * 2^(e-1) / 10^(k+1)
    let delta = Frac::new(nn.mul(&unit), dd.shl(1));
    let two_f = Big::pow2(f);
    let h16 = Big::from_u64(hu).shl(4);
    let top = unit.sub(&h16); // 16 * (t0 - half_ulp)
    let mut cuts: Vec<Frac> = Vec::new();
    let mut breaks: Vec<(Big, Big)> = Vec::new();
    cuts.push(Frac::half_below(&h16));
    cuts.push(Frac::half_below(&h16.add_u64(16)));
    cuts.push(Frac::half_below(&top.sub_u64(16)));
    cuts.push(Frac::half_below(&top));
    cuts.push(Frac::half_below(&top.add_u64(16)));
    for j in 1..=9u64 {
        cuts.push(Frac::half_below(&two_f.mul_u64(j)));
    }
    for j in 0..10u64 {
        let tie = two_f.mul_u64(2 * j + 1).shr(1);
        cuts.push(Frac::half_below(&tie));
        cuts.push(Frac::half_below(&tie.add_u64(1)));
        breaks.push((tie.clone(), tie));
    }
    breaks.push((h16.clone(), h16.add_u64(15)));
    breaks.push((top.sub_u64(16), top.add_u64(15)));
    cuts.push(delta.clone());
    cuts.push(Frac::new(unit.mul(&delta.d).sub(&delta.n), delta.d.clone()));
    for j in 0..10u64 {
        cuts.push(Frac::new(unit.mul_u64(2 * j + 1), Big::from_u64(20)));
    }
    cuts.push(Frac::int(Big::zero()));
    cuts.push(Frac::int(unit.clone()));
    cuts.sort();
    cuts.dedup();

    // Windows: RADIUS around every cut and around every fallback region.
    let mut spans: Vec<(Frac, Frac)> = cuts.iter().map(|c| (c.minus_sat(RADIUS), c.plus(RADIUS))).collect();
    for (lo, hi) in &breaks {
        spans.push((Frac::half_below(lo).minus_sat(RADIUS), Frac::half_below(&hi.add_u64(1)).plus(RADIUS)));
    }
    spans.sort_by(|p, q| p.0.cmp(&q.0));
    let mut wins: Vec<(Frac, Frac)> = Vec::new();
    for (lo, hi) in spans {
        let hi = core::cmp::min(hi, Frac::int(unit.clone()));
        match wins.last_mut() {
            Some(last) if lo <= last.1 => {
                if hi > last.1 {
                    last.1 = hi;
                }
            }
            _ => wins.push((lo, hi)),
        }
    }

    // Gaps between consecutive cuts wider than 2*RADIUS: one evaluation each,
    // unless the fast path gives up there (then the gap lies in a window and
    // its significands are checked one by one or by residue class).
    let mut gaps = 0u64;
    for w in cuts.windows(2) {
        let (ca, cb) = (&w[0], &w[1]);
        if cb.minus_sat(2 * RADIUS) <= *ca {
            continue;
        }
        let rep = ca.floor().add_u64(2);
        let mut counted = false;
        for even in [false, true] {
            match fast_value(&fast, &rep) {
                None => {
                    if !wins.iter().any(|(lo, hi)| lo <= ca && cb <= hi) {
                        failures.push(format!("raw {raw_exp}: fallback gap at {rep} outside every window"));
                    }
                }
                Some(mv) => {
                    counted = true;
                    let sv = spec_value(&Frac::int(rep.clone()), &delta, &unit, even);
                    if mv != sv {
                        failures.push(format!("raw {raw_exp}: gap at {} even={even}: model {mv} spec {sv}", rep.to_hex()));
                    }
                }
            }
        }
        gaps += counted as u64;
    }

    let n_mod = nn.rem(&dd);
    let (blo, bhi) = (Big::from_u64(s_lo), Big::from_u64(s_hi));
    let mut sigs = 0u64;
    let mut classes = 0u64;
    let mut class_sigs = Big::zero();
    let mut body = String::new();
    for (lo, hi) in &wins {
        // y = sig*N mod D with y * U / D in [lo, hi]
        let ylo = Frac::new(lo.n.mul(&dd), lo.d.mul(&unit)).ceil();
        let mut yhi = Frac::new(hi.n.mul(&dd), hi.d.mul(&unit)).floor();
        let dm1 = dd.sub_u64(1);
        if yhi > dm1 {
            yhi = dm1;
        }
        if ylo > yhi {
            continue;
        }
        let count = count_mod_window(&n_mod, &dd, &blo, &bhi, &ylo, &yhi);
        if count.is_zero() {
            continue;
        }
        if let Some(list) = solve_mod_window(&n_mod, &dd, &blo, &bhi, &ylo, &yhi, LIMIT as usize) {
            for sb in list {
                let sig = sb.to_u64().unwrap();
                let (got, defect) = model_decimal(target, bits_of(target, raw_exp, sig, sub));
                let want = shortest(sig, e, false);
                let _ = writeln!(body, "S {tag} {sig:#x} {}e{}", want.digits, want.exp);
                if got != want || defect.is_some() {
                    failures.push(format!("raw {raw_exp} sig {sig:#x}: model {got:?} {defect:?} reference {want:?}"));
                }
                sigs += 1;
            }
            continue;
        }
        // Clustered window: settle residue classes.
        let ny = yhi.sub(&ylo).add_u64(1);
        if ny > Big::from_u64(LIMIT_RESIDUES) {
            failures.push(format!("raw {raw_exp}: window with {count} sigs over {ny} residues unresolved"));
            continue;
        }
        let inv = inv_mod(&n_mod, &dd);
        let mut y = ylo.clone();
        while y <= yhi {
            let s0 = y.mul(&inv).rem(&dd);
            let first = if s0 >= blo { s0 } else { s0.add(&blo.sub(&s0).add(&dd).sub_u64(1).div(&dd).mul(&dd)) };
            if first <= bhi {
                let cnt = bhi.sub(&first).div(&dd).add_u64(1);
                let last = first.add(&cnt.sub_u64(1).mul(&dd));
                let mut parities = alloc::vec![first.is_odd()];
                if cnt > Big::one() {
                    let second = first.add(&dd);
                    if second.is_odd() != first.is_odd() {
                        parities.push(second.is_odd());
                    }
                }
                let x = Frac::new(y.mul(&unit), dd.clone());
                // Q = floor(Y - sig*kappa); over the class Y mod U = x.
                let d_first = Frac::new(kabs.mul(&first), kden.clone());
                let d_last = Frac::new(kabs.mul(&last), kden.clone());
                let xs = Frac::new(x.n.add(&unit.mul(&x.d)), x.d.clone());
                let sub_f = |p: &Frac, q: &Frac| Frac::new(p.n.mul(&q.d).sub(&q.n.mul(&p.d)), p.d.mul(&q.d));
                let add_f = |p: &Frac, q: &Frac| Frac::new(p.n.mul(&q.d).add(&q.n.mul(&p.d)), p.d.mul(&q.d));
                let (lo_v, hi_v) = if !kneg {
                    (sub_f(&xs, &d_last).floor(), sub_f(&xs, &d_first).floor())
                } else {
                    (add_f(&xs, &d_first).floor(), add_f(&xs, &d_last).floor())
                };
                assert!(hi_v.sub(&lo_v) <= Big::from_u64(2), "error bound violated");
                let mut outcomes = String::new();
                for &odd in &parities {
                    let so = spec_outcome(&x, &delta, &unit, !odd);
                    let sv = spec_value(&x, &delta, &unit, !odd);
                    let mut paths = String::new();
                    let mut v = lo_v.clone();
                    while v <= hi_v {
                        let (wq, fr) = v.divrem(&unit);
                        let w = wq.to_u64().unwrap() as i64 - 1;
                        let (mv, path) = model_value(&fast, &fr, !odd, w);
                        if !paths.contains(path) {
                            paths.push(path);
                        }
                        if let Some(mv) = mv {
                            if mv != sv {
                                failures.push(format!("raw {raw_exp}: class y={y} odd={odd} R={fr}: model {mv} spec {sv}"));
                            }
                        }
                        v = v.add_u64(1);
                    }
                    let rep = if first.is_odd() == odd { first.clone() } else { first.add(&dd) };
                    if paths.contains('s') {
                        // Schubfach over the whole parity class, from its two ends.
                        let rep_last = if last.is_odd() == odd { last.clone() } else { last.sub(&dd) };
                        let ends = [rep.to_u64().unwrap(), rep_last.to_u64().unwrap()];
                        let states: Vec<_> = ends.iter().map(|&sg| fallback_state(&fast, sg, &nn, &dd)).collect();
                        if states[0].is_none() || states[0] != states[1] {
                            failures.push(format!("raw {raw_exp}: class y={y} odd={odd}: Schubfach state not constant"));
                        }
                        for &sg in &ends {
                            let n = Big::from_u64(sg).mul(&nn).div(&dd).to_u64().unwrap();
                            let bits = bits_of(target, raw_exp, sg, sub);
                            let sb = target.sig_bits();
                            let exp_raw = if sub { 0 } else { raw_exp as u32 };
                            let (got, kk) = yy::schubfach(target, bits & ((1 << sb) - 1), exp_raw, sg, e);
                            if kk != k || got as i128 - 10 * n as i128 != sv as i128 {
                                failures.push(format!("raw {raw_exp}: class y={y} sig {sg:#x}: Schubfach {got}e{kk} spec {sv} above 10*{n}"));
                            }
                        }
                    }
                    // Cross-check the structural specification with the reference.
                    let sig = rep.to_u64().unwrap();
                    let n = Big::from_u64(sig).mul(&nn).div(&dd).to_u64().unwrap();
                    let dec = Decimal { digits: 10 * n + sv as u64, exp: k }.normalized();
                    if dec != shortest(sig, e, false) {
                        failures.push(format!("raw {raw_exp}: structural spec disagrees with reference at sig {sig:#x}"));
                    }
                    let tag_s = match so {
                        Outcome::Coarse(c) => format!("C{c}"),
                        Outcome::Fine(d) => format!("F{d}"),
                    };
                    let _ = write!(outcomes, " {}{tag_s}/{paths}", if odd { "odd:" } else { "even:" });
                }
                let _ = writeln!(body, "K {tag} y={} first={} count={}{}", y.to_hex(), first.to_hex(), cnt, outcomes);
                classes += 1;
                class_sigs = class_sigs.add(&cnt);
            }
            y = y.add_u64(1);
        }
    }

    let mut text = String::new();
    let _ = writeln!(
        text,
        "E {tag} e={e} k={k} h={} pow10={:032x} half_ulp={hu:#x} margin={margin}{} cuts={} gaps={gaps} windows={} sigs={sigs} classes={classes} class_sigs={class_sigs}",
        fast.h,
        fast.pow10,
        if kneg { "(over)" } else { "" },
        cuts.len(),
        wins.len()
    );
    text.push_str(&body);
    Section { text, failures, sigs, classes, class_sigs, gaps }
}

/// The powers of two (`sig_raw == 0`) of a target, checked one by one.
pub fn irregular_lines(target: Target) -> (String, Vec<String>) {
    let mut text = String::new();
    let mut failures = Vec::new();
    for raw in 1..=target.max_raw_exp() {
        let bits = (raw as u64) << target.sig_bits();
        let (got, defect) = model_decimal(target, bits);
        let q = raw - target.exp_offset();
        // raw 1 is regular in IEEE terms (no binade below halves the spacing).
        let want = shortest(1u64 << target.sig_bits(), q, raw > 1);
        let _ = writeln!(text, "I {raw} {}e{}", want.digits, want.exp);
        if got != want || defect.is_some() {
            failures.push(format!("power of two raw {raw}: model {got:?} {defect:?} reference {want:?}"));
        }
    }
    (text, failures)
}

/// The section list of a target: (raw_exp, s_lo, s_hi, tag).
pub fn plan(target: Target) -> Vec<(i32, u64, u64, String)> {
    let sb = target.sig_bits();
    let mut v = Vec::new();
    v.push((1, 1, (1u64 << sb) - 1, String::from("sub")));
    for raw in 1..=target.max_raw_exp() {
        v.push((raw, (1u64 << sb) + 1, (1u64 << (sb + 1)) - 1, format!("{raw}")));
    }
    v
}

/// The certificate header of a target.
pub fn header(target: Target) -> &'static str {
    match target {
        Target::YyjsonF64 => "# floatproof certificate v1: yyjson 0.13.0 f64_bin_to_dec (yy fast path + Schubfach fallback)\n",
        Target::YyjsonF32 => "# floatproof certificate v1: yyjson 0.13.0 f32_bin_to_dec (yy fast path + Schubfach fallback)\n",
        Target::YyF64 => "# floatproof certificate v1: yy_double.c f64_bin_to_dec (c_numconv_benchmark bdacf33, yy fast + full path)\n",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiplier_matches_product() {
        let mut st = 7u64;
        for target in Target::ALL {
            for _ in 0..3000 {
                st ^= st << 13;
                st ^= st >> 7;
                st ^= st << 17;
                let raw = 1 + (st % target.max_raw_exp() as u64) as i32;
                let fast = Fast::new(target, raw - target.exp_offset());
                let sig = (st >> 11) & ((1u64 << (target.sig_bits() + 1)) - 1) | 1;
                let (m, s) = fast.multiplier();
                let q = Big::from_u64(sig).mul(&Big::from_u128(m)).shr(s);
                let (hi, lo) = fast.product(sig);
                let f = target.frac_bits();
                assert_eq!(q.shr(f), Big::from_u64(hi), "{target:?} raw {raw}");
                assert_eq!(q.low_bits(f), Big::from_u64(lo), "{target:?} raw {raw}");
            }
        }
    }

    #[test]
    fn a_few_sections_certify() {
        for (target, raw) in [(Target::YyjsonF64, 1075), (Target::YyjsonF64, 1), (Target::YyF64, 1080), (Target::YyjsonF32, 150), (Target::YyjsonF32, 1)] {
            for (r, lo, hi, tag) in plan(target).into_iter().filter(|p| p.0 == raw) {
                let s = section(target, r, lo, hi, &tag);
                assert!(s.failures.is_empty(), "{target:?} {:?}", s.failures);
            }
        }
    }
}
