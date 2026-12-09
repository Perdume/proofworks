//! Certificates that Go's printing and parsing by fast unrounded scaling
//! (`internal/strconv/uscale.go`, modelled in [`crate::gouscale`]) are exact.
//! The argument is in GOUSCALE.md; in short:
//!
//! * **Lemma U** (any word size `w`, proved by hand, checked exhaustively for
//!   `w = 2..=8` by [`lemma_u`]): if `pm = ceil(P)` and `tau = x * P / 2^(2w)`
//!   has fractional part `f = 0` or `2^-w < f <= 1 - 2^-(w-1)`, then
//!   `uscale(x)` returns the exact unrounded value of `tau / 2^s`.
//! * Every `uscale` call of a binade (printing) or a power of ten (parsing)
//!   takes `x = j * 2^k` for `j` in an interval, and `tau = j * 2^a * 5^c`.
//!   The `j` whose `f` lies in the two thin windows are counted with floor_sum
//!   and listed (`D` lines); each listed call is run through the model and
//!   compared with the exact unrounded value. Where they differ, every input
//!   that makes that call is run through the whole model and the big-integer
//!   reference (`X` lines).
//! * **Lemma S** / **Lemma P** (GOUSCALE.md): with exact unrounded values,
//!   `shortFloat` and `parseFloat` return the specification, given per-section
//!   premises that the certificate checks (decimal width in `[1, 10)`, shift in
//!   `[0, 63]`, table entry `ceil(10^p * 2^(127 - lp))`, no rounding past the
//!   top of the binade). Inputs outside a premise are evaluated one by one
//!   (`X` and `I` lines).
//!
//! The text is fully determined by Go's constants, so the Python checker
//! (`tools/check_gouscale.py`) must print the same bytes.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use crate::bigint::{Big, count_mod_window, solve_mod_window};
use crate::format::{F32, F64, Format};
use crate::gouscale::{self as go, GoFloat};
use crate::reference::{self, Decimal, ratio};

/// Most window members a section may list.
pub const LIMIT: usize = 256;

/// Go's parse call range for `p` (atof64/atof32 send larger and smaller `p`
/// to the infinity and zero shortcuts).
pub fn parse_p_range(f: &Format) -> (i64, i64) {
    if f.frac_bits == 52 { (-345, 310) } else { (-70, 40) }
}

fn go_of(f: &Format) -> GoFloat {
    GoFloat::of(f)
}

/// `2^a * 5^c` as a fraction in lowest terms.
pub fn two_five(a: i64, c: i64) -> (Big, Big) {
    let (mut n, mut d) = (Big::one(), Big::one());
    if a >= 0 {
        n = n.shl(a as u32);
    } else {
        d = d.shl((-a) as u32);
    }
    if c >= 0 {
        n = n.mul(&Big::pow(5, c as u32));
    } else {
        d = d.mul(&Big::pow(5, (-c) as u32));
    }
    (n, d)
}

/// The exact unrounded value of `j * 2^a * 5^c`: floor with the sticky bit ORed in.
pub fn exact_unrounded(j: u64, a: i64, c: i64) -> u64 {
    let (n, d) = two_five(a, c);
    let (q, r) = n.mul_u64(j).divrem(&d);
    q.to_u64().expect("unrounded value above 64 bits") | (!r.is_zero()) as u64
}

/// Checks of the table entries used: `pm = ceil(10^p * 2^(127 - lp))` with
/// `2^127 <= 10^p * 2^(127 - lp) < 2^128` and `pm = hi*2^64 - lo`.
pub fn table_line(tab: &[(u64, u64)], failures: &mut Vec<String>) -> String {
    let mut exact = 0;
    for (i, &(hi, lo)) in tab.iter().enumerate() {
        let p = go::POW10_MIN as i64 + i as i64;
        let lp = go::log2_pow10(p);
        let (n, d) = ratio(&Big::one(), (127 - lp) as i32, p as i32);
        let lo_ok = n >= d.shl(127) && n < d.shl(128);
        let (q, r) = n.divrem(&d);
        let pm = if r.is_zero() { q } else { q.add_u64(1) };
        exact += r.is_zero() as u32;
        let stored = Big::from_u64(hi).shl(64).sub(&Big::from_u64(lo));
        if !lo_ok || pm != stored {
            failures.push(format!("table entry p={p}: stored {} want {} (lp={lp}, in range {lo_ok})", stored.to_hex(), pm.to_hex()));
        }
    }
    format!("T pow10 p={}..{} entries={} exact={exact}", go::POW10_MIN, go::POW10_MAX, tab.len())
}

/// The danger windows of `f = (j*N mod D) / D`: `(1, floor(D/2^64))` and
/// `(D - ceil(D/2^63) + 1, D - 1)`; `None` when `D <= 2^63` (both empty).
fn windows(d: &Big) -> Option<((Big, Big), (Big, Big))> {
    if *d <= Big::pow2(63) {
        return None;
    }
    let a_hi = d.shr(64);
    let ceil63 = d.add(&Big::pow2(63)).sub_u64(1).shr(63);
    let b_lo = d.sub(&ceil63).add_u64(1);
    Some(((Big::one(), a_hi), (b_lo, d.sub_u64(1))))
}

/// Count (exact, danger) over `j` in `[j0, j1]` for `tau = j * N / D`, and
/// list the danger `j` (sorted). `Err` if more than LIMIT.
fn scan(n: &Big, d: &Big, j0: u64, j1: u64) -> Result<(u64, u64, Vec<u64>), String> {
    let total = j1 - j0 + 1;
    let exact = if *d == Big::one() {
        total
    } else {
        let bj1 = Big::from_u64(j1).div(d);
        let bj0 = Big::from_u64(j0 - 1).div(d);
        bj1.sub(&bj0).to_u64().unwrap()
    };
    let Some(((a_lo, a_hi), (b_lo, b_hi))) = windows(d) else {
        return Ok((exact, 0, Vec::new()));
    };
    let (bj0, bj1) = (Big::from_u64(j0), Big::from_u64(j1));
    // Complement: everything not exact and not in the middle [a_hi+1, b_lo-1].
    let mid = count_mod_window(n, d, &bj0, &bj1, &a_hi.add_u64(1), &b_lo.sub_u64(1)).to_u64().unwrap();
    let danger = total - exact - mid;
    if danger == 0 {
        return Ok((exact, 0, Vec::new()));
    }
    if danger as usize > LIMIT {
        return Err(format!("{danger} window members (limit {LIMIT})"));
    }
    let mut js = Vec::new();
    for (lo, hi) in [(a_lo, a_hi), (b_lo, b_hi)] {
        if lo > hi {
            continue;
        }
        let v = solve_mod_window(n, d, &bj0, &bj1, &lo, &hi, LIMIT).ok_or("listing overflow")?;
        js.extend(v.iter().map(|b| b.to_u64().unwrap()));
    }
    js.sort_unstable();
    if js.len() as u64 != danger {
        return Err(format!("listed {} of {danger}", js.len()));
    }
    Ok((exact, danger, js))
}

/// Tie the section's `tau = j * 2^a * 5^c` to the real call: at a few `j`
/// outside the windows, `uscale(j << k)` must equal the exact unrounded value
/// of `tau / 2^s` (as lemma U says).
#[allow(clippy::too_many_arguments)]
fn spot(pre: &go::Scaler, k: i64, a_s: i64, c: i64, js: [u64; 3], danger: &[u64], tag: &str, f: &Format, failures: &mut Vec<String>) {
    for j in js {
        if danger.contains(&j) {
            continue;
        }
        let code = go::uscale(j << k, pre);
        let want = exact_unrounded(j, a_s, c);
        if code != want {
            failures.push(format!("{} {tag}: uscale(j={j:#x}) = {code:#x}, exact {want:#x} outside the windows", f.name));
        }
    }
}

fn dec(d: Decimal) -> String {
    format!("{}e{}", d.digits, d.exp)
}

/// Bits of a finite positive value of `f` with raw exponent `r` and fraction `frac`.
fn bits_of(f: &Format, r: u64, frac: u64) -> u64 {
    r << f.frac_bits | frac
}

/// Model output for a bit pattern, checked against the reference. Returns the
/// `X`/`I` payload or pushes a failure.
fn eval_format(tab: &[(u64, u64)], f: &Format, bits: u64, failures: &mut Vec<String>) -> String {
    let g = go_of(f);
    let got = go::shortest(tab, &g, bits);
    let want = match f.decode(bits) {
        crate::format::Class::Finite { c, q, narrow_below, .. } => reference::shortest(c, q, narrow_below),
        _ => unreachable!(),
    };
    if got != want {
        failures.push(format!("{} bits {bits:#x}: Go model {} reference {}", f.name, dec(got), dec(want)));
    }
    dec(got)
}

/// One printing section: a binade `r >= 1` without its power of two (or all
/// of `r = 1`), or the subnormals with `L`-bit fractions (`tag = "sub<L>"`).
pub fn format_section(tab: &[(u64, u64)], f: &Format, r: u64, sub_len: u32) -> (Vec<String>, Vec<String>) {
    let g = go_of(f);
    let mb = f.frac_bits as i64;
    let bias = f.bias as i64;
    let mut lines = Vec::new();
    let mut failures = Vec::new();
    // (e, z, tag, first sig, last sig, j range); sig = full significand.
    let (e, z, tag, s_lo, s_hi) = if sub_len == 0 {
        let e = r as i64 - bias - 63;
        let s_lo = if r == 1 { 1u64 << mb } else { (1u64 << mb) + 1 };
        (e, 63 - mb, format!("{r}"), s_lo, (1u64 << (mb + 1)) - 1)
    } else {
        let l = sub_len as i64;
        (1 - bias - (64 - l) - mb, 64 - l, format!("sub{l}"), 1u64 << (l - 1), (1u64 << l) - 1)
    };
    let (j0, j1) = (2 * s_lo - 1, 2 * s_hi + 1);
    let p = -go::log10_pow2(e + z);
    let lp = go::log2_pow10(p);
    let s = -(e + lp + 3);
    let raw = if sub_len == 0 { r } else { 0 };
    // Premises of lemma S: width 2^(e+z) * 10^p in [1, 10); shift in [0, 63].
    let (wn, wd) = ratio(&Big::one(), (e + z) as i32, p as i32);
    if !(wn >= wd && wn < wd.mul_u64(10)) {
        failures.push(format!("{} section {tag}: width 2^{} * 10^{p} outside [1, 10)", f.name, e + z));
    }
    if !(0..=63).contains(&s) {
        failures.push(format!("{} section {tag}: shift {s} outside [0, 63]", f.name));
    }
    if !(go::POW10_MIN as i64..=go::POW10_MAX as i64).contains(&p) {
        failures.push(format!("{} section {tag}: p={p} outside the table", f.name));
        return (lines, failures);
    }
    // Significands whose interval reaches below 10: (2 sig - 1) * width < 20.
    let mut explicit = Vec::new();
    let mut sig = s_lo;
    while sig <= s_hi && Big::from_u64(2 * sig - 1).mul(&wn) < wd.mul_u64(20) {
        explicit.push(sig);
        sig += 1;
        if explicit.len() > LIMIT {
            failures.push(format!("{} section {tag}: too many small significands", f.name));
            return (lines, failures);
        }
    }
    // tau = x * P / 2^128 with x = j * 2^(z-1), P = 5^p * 2^(p + 127 - lp).
    let (a, c) = (z - 2 + p - lp, p);
    let (n, d) = two_five(a, c);
    let pre = go::prescale(tab, e, p, lp);
    let mut detail = Vec::new();
    let mut x_sigs: Vec<u64> = explicit.clone();
    let (exact, danger) = match scan(&n, &d, j0, j1) {
        Err(why) => {
            failures.push(format!("{} section {tag}: {why}", f.name));
            return (lines, failures);
        }
        Ok((exact, danger, js)) => {
            spot(&pre, z - 1, a - s, c, [j0, j0 / 2 + j1 / 2, j1], &js, &tag, f, &mut failures);
            for j in js {
                let code = go::uscale(j << (z - 1), &pre);
                let want = exact_unrounded(j, a - s, c);
                detail.push(format!("D {tag} j={j:x} code={code:x} exact={want:x} {}", if code == want { "same" } else { "DIFF" }));
                if code != want {
                    // Every significand that makes this call: m = 2j (j even),
                    // min of (j+1)/2 and max of (j-1)/2 (j odd).
                    let cands = if j % 2 == 0 { [Some(j / 2), None] } else { [Some(j.div_ceil(2)), Some((j - 1) / 2)] };
                    x_sigs.extend(cands.into_iter().flatten().filter(|&s| s >= s_lo && s <= s_hi));
                }
            }
            (exact, danger)
        }
    };
    x_sigs.sort_unstable();
    x_sigs.dedup();
    lines.push(format!("E {tag} e={e} z={z} p={p} s={s} j={j0:x}..{j1:x} tau=j*2^{a}*5^{c} exact={exact} danger={danger} explicit={}", x_sigs.len()));
    lines.extend(detail);
    for sig in x_sigs {
        let frac = if sub_len == 0 { sig - (1 << mb) } else { sig };
        let out = eval_format(tab, f, bits_of(f, raw, frac), &mut failures);
        lines.push(format!("X {tag} {sig:x} {out}"));
    }
    let _ = g;
    (lines, failures)
}

/// The power-of-two significand of binade `r >= 2` (the skewed interval),
/// evaluated whole: `I <r> p=<p> <digits>e<exp>`.
pub fn irregular_line(tab: &[(u64, u64)], f: &Format, r: u64, failures: &mut Vec<String>) -> String {
    let mb = f.frac_bits as i64;
    let e = r as i64 - f.bias as i64 - 63;
    let z = 63 - mb;
    let p = -go::skewed(e + z);
    // Premise of the skewed branch: 3/4 * 2^(e+z) * 10^p in [1, 10).
    let (wn, wd) = ratio(&Big::from_u64(3), (e + z - 2) as i32, p as i32);
    if !(wn >= wd && wn < wd.mul_u64(10)) {
        failures.push(format!("{} binade {r}: skewed width outside [1, 10) (p={p})", f.name));
    }
    let out = eval_format(tab, f, bits_of(f, r, 0), failures);
    format!("I {r} p={p} {out}")
}

/// The sections of a printing certificate, in file order.
pub fn format_plan(f: &Format) -> Vec<(u64, u32)> {
    let max_raw = (1u64 << f.exp_bits) - 2;
    let mut v: Vec<(u64, u32)> = (1..=f.frac_bits).map(|l| (0, l)).collect();
    v.extend((1..=max_raw).map(|r| (r, 0)));
    v
}

/// Round `d * 10^p` to nearest even in format `f` by big integers: bits and
/// whether it overflowed to infinity.
pub fn round_decimal(f: &Format, d: u64, p: i64) -> (u64, bool) {
    let mb = f.frac_bits as i64;
    let bias = f.bias as i64;
    let (num, den) = ratio(&Big::from_u64(d), 0, p as i32);
    // k with 2^k <= num/den < 2^(k+1).
    let mut k = num.bits() as i64 - den.bits() as i64;
    let ge = |k: i64| -> bool { if k >= 0 { num >= den.shl(k as u32) } else { num.shl((-k) as u32) >= den } };
    while !ge(k) {
        k -= 1;
    }
    while ge(k + 1) {
        k += 1;
    }
    let q_min = 1 - bias - mb;
    let mut q = (k - mb).max(q_min);
    let (n2, d2) = if q >= 0 { (num.clone(), den.shl(q as u32)) } else { (num.shl((-q) as u32), den.clone()) };
    let (m, r) = n2.divrem(&d2);
    let mut m = m.to_u64().expect("mantissa fits");
    let twice = r.shl(1);
    if twice > d2 || (twice == d2 && m % 2 == 1) {
        m += 1;
    }
    if m == 1 << (mb + 1) {
        m >>= 1;
        q += 1;
    }
    let inf = (1u64 << f.exp_bits) - 1;
    if m < 1 << mb {
        return (m, false);
    }
    let biased = q + bias + mb;
    if biased >= inf as i64 {
        return (inf << mb, true);
    }
    ((m - (1 << mb)) | (biased as u64) << mb, false)
}

fn eval_parse(tab: &[(u64, u64)], f: &Format, d: u64, p: i64, failures: &mut Vec<String>) -> String {
    let got = go::parse_float(tab, &go_of(f), d, p);
    let want = round_decimal(f, d, p);
    if got != want {
        failures.push(format!(
            "{} parse {d}e{p}: Go model {:#x}{} reference {:#x}{}",
            f.name,
            got.0,
            if got.1 { "(inf)" } else { "" },
            want.0,
            if want.1 { "(inf)" } else { "" }
        ));
    }
    format!("{:x}{}", got.0, if got.1 { " range" } else { "" })
}

/// The parsing sections of one power of ten: the normal path (`E` line, all
/// `x` in `[2^63, 2^64)`) when some bit length takes it, then one `C` line per
/// bit length `b` that takes the capped (subnormal) path.
pub fn parse_section(tab: &[(u64, u64)], f: &Format, p: i64) -> (Vec<String>, Vec<String>) {
    let g = go_of(f);
    let mb = f.frac_bits as i64;
    let cap = f.bias as i64 - 1 + mb;
    let lp = go::log2_pow10(p);
    let mut lines = Vec::new();
    let mut failures = Vec::new();
    // b takes the normal path iff mb + 1 - b - lp <= cap.
    let b_normal = mb + 1 - lp - cap;
    if b_normal <= 64 {
        let (e_x, s) = (mb + 1 - 64 - lp, 60 - mb);
        let (e1, s1) = go::parse_shift(&g, 64, p);
        if (e1, s1) != (e_x, s) {
            failures.push(format!("{} parse p={p}: normal shift {s1} (want {s})", f.name));
        }
        // Premise of lemma P: w = x * 2^e_x * 10^p < 2^(mb+2) - 1 for x < 2^64.
        let (wn, wd) = ratio(&Big::pow2(64).sub_u64(1), e_x as i32, p as i32);
        if wn >= wd.mul(&Big::pow2((mb + 2) as u32).sub_u64(1)) {
            failures.push(format!("{} parse p={p}: largest scaled value reaches 2^{} - 1", f.name, mb + 2));
        }
        let (a, c) = (p - 1 - lp, p);
        let (n, d) = two_five(a, c);
        let pre = go::prescale(tab, e_x, p, lp);
        match scan(&n, &d, 1 << 63, u64::MAX) {
            Err(why) => failures.push(format!("{} parse p={p}: {why}", f.name)),
            Ok((exact, danger, js)) => {
                spot(&pre, 0, a - s, c, [1 << 63, 3 << 62, u64::MAX], &js, &format!("parse {p}"), f, &mut failures);
                lines.push(format!("E {p} lp={lp} s={s} x=8000000000000000..ffffffffffffffff tau=x*2^{a}*5^{c} exact={exact} danger={danger}"));
                for x in js {
                    let code = go::uscale(x, &pre);
                    let want = exact_unrounded(x, a - s, c);
                    lines.push(format!("D {p} x={x:x} code={code:x} exact={want:x} {}", if code == want { "same" } else { "DIFF" }));
                    if code != want {
                        for k in 0..=x.trailing_zeros().min(63) as i64 {
                            if 64 - k >= b_normal {
                                let d = x >> k;
                                let out = eval_parse(tab, f, d, p, &mut failures);
                                lines.push(format!("X {p} d={d:x} {out}"));
                            }
                        }
                    }
                }
            }
        }
    }
    for b in 1..=(b_normal - 1).min(64) {
        let (e, s) = go::parse_shift(&g, b, p);
        if e != cap {
            failures.push(format!("{} parse p={p} b={b}: exponent {e} is not the cap", f.name));
        }
        if s >= 64 {
            // Zero shortcut: every d < 2^b must have d * 10^p <= 2^-(cap+1).
            let (n, d) = ratio(&Big::pow2(b as u32).sub_u64(1), (cap + 1) as i32, p as i32);
            if n > d {
                failures.push(format!("{} parse p={p} b={b}: zero shortcut taken above half the smallest subnormal", f.name));
            }
            lines.push(format!("C {p} b={b} s={s} zero"));
            continue;
        }
        if s < 0 {
            failures.push(format!("{} parse p={p} b={b}: negative shift {s}", f.name));
            continue;
        }
        let (a, c) = (64 - b + p - 1 - lp, p);
        let (n, d) = two_five(a, c);
        let pre = go::prescale(tab, e - (64 - b), p, lp);
        match scan(&n, &d, 1 << (b - 1), if b == 64 { u64::MAX } else { (1 << b) - 1 }) {
            Err(why) => failures.push(format!("{} parse p={p} b={b}: {why}", f.name)),
            Ok((exact, danger, js)) => {
                let (j0, j1) = (1u64 << (b - 1), if b == 64 { u64::MAX } else { (1 << b) - 1 });
                spot(&pre, 64 - b, a - s, c, [j0, j0 / 2 + j1 / 2, j1], &js, &format!("parse {p} b={b}"), f, &mut failures);
                lines.push(format!("C {p} b={b} s={s} tau=j*2^{a}*5^{c} exact={exact} danger={danger}"));
                for j in js {
                    let code = go::uscale(j << (64 - b), &pre);
                    let want = exact_unrounded(j, a - s, c);
                    lines.push(format!("D {p} b={b} j={j:x} code={code:x} exact={want:x} {}", if code == want { "same" } else { "DIFF" }));
                    if code != want {
                        let out = eval_parse(tab, f, j, p, &mut failures);
                        lines.push(format!("X {p} d={j:x} {out}"));
                    }
                }
            }
        }
    }
    (lines, failures)
}

/// Header and summary of a certificate.
pub fn header(kind: &str, f: &Format) -> String {
    let mut h = String::new();
    let _ = writeln!(h, "# Go strconv {kind} certificate, {} (internal/strconv/uscale.go, go1.27.0..go1.27.5,", f.name);
    let _ = writeln!(h, "# uscale.go sha256 bd6b0f22f08b35182c18103b1dad93590bb54f007da1eda908daf44f4331a8b8).");
    let _ = writeln!(h, "# Table: data/go_pow10tab.txt (Go's pow10tab.go sha256 aae76904...). Format: GOUSCALE.md.");
    h
}

/// Assemble a certificate from per-section outputs (in plan order).
pub fn assemble(head: String, table: String, sections: Vec<(Vec<String>, Vec<String>)>, extra: Vec<String>) -> (String, Vec<String>) {
    let mut text = head;
    text.push_str(&table);
    text.push('\n');
    let mut failures = Vec::new();
    let (mut e, mut dl, mut diff, mut xl) = (0u64, 0u64, 0u64, 0u64);
    for (lines, fails) in sections.into_iter() {
        for l in lines {
            match l.as_bytes()[0] {
                b'E' | b'C' => e += 1,
                b'D' => {
                    dl += 1;
                    diff += l.ends_with("DIFF") as u64;
                }
                b'X' => xl += 1,
                _ => {}
            }
            text.push_str(&l);
            text.push('\n');
        }
        failures.extend(fails);
    }
    let il = extra.len();
    for l in extra {
        text.push_str(&l);
        text.push('\n');
    }
    let _ = writeln!(text, "S sections={e} window_calls={dl} differing_calls={diff} explicit={xl} irregular={il} failures={}", failures.len());
    (text, failures)
}

/// Derive the printing certificate of `f` sequentially (the CLI runs the
/// sections on threads and calls [`assemble`] the same way).
pub fn format_cert(tab: &[(u64, u64)], f: &Format) -> (String, Vec<String>) {
    let mut tf = Vec::new();
    let t = table_line(tab, &mut tf);
    let secs: Vec<_> = format_plan(f).into_iter().map(|(r, l)| format_section(tab, f, r, l)).collect();
    let mut irr_f = Vec::new();
    let irr: Vec<String> = (2..(1u64 << f.exp_bits) - 1).map(|r| irregular_line(tab, f, r, &mut irr_f)).collect();
    let (text, mut fails) = assemble(header("shortest-output", f), t, secs, irr);
    fails.extend(tf);
    fails.extend(irr_f);
    (text, fails)
}

/// Derive the parsing certificate of `f` sequentially.
pub fn parse_cert(tab: &[(u64, u64)], f: &Format) -> (String, Vec<String>) {
    let mut tf = Vec::new();
    let t = table_line(tab, &mut tf);
    let (p0, p1) = parse_p_range(f);
    let secs: Vec<_> = (p0..=p1).map(|p| parse_section(tab, f, p)).collect();
    let (text, mut fails) = assemble(header("parsing", f), t, secs, Vec::new());
    fails.extend(tf);
    (text, fails)
}

/// Lemma U, exhaustively for a word of `w` bits: for every `x`, `hi`, `lo`
/// (with `pm = hi*2^w - lo >= 1`), shift `s < w` and every real `P` in
/// `(pm - 1, pm]`, if `T = x*P` has `T mod 2^(2w)` equal to 0 or in
/// `(2^w, 2^(2w) - 2^(w+1)]`, then `uscale_w` returns the unrounded value
/// of `T / 2^(2w+s)`. Returns the number of (x, hi, lo, s) cases and failures.
pub fn lemma_u(w: u32) -> (u64, Vec<String>) {
    let big_g: i128 = 1 << (2 * w);
    let lw: i128 = 1 << w;
    let mut fails = Vec::new();
    let mut cases = 0u64;
    for x in 0..(1u64 << w) {
        for hi in 0..(1u64 << w) {
            for lo in 0..(1u64 << w) {
                let pm = (hi as i128) * lw - lo as i128;
                if pm < 1 {
                    continue;
                }
                for s in 0..w as i64 {
                    cases += 1;
                    let c = go::uscale_w(w, x, hi, lo, s);
                    let mut check = |want: u64, why: &str| {
                        if c != want && fails.len() < 10 {
                            fails.push(format!("w={w} x={x} hi={hi} lo={lo} s={s}: uscale {c} want {want} ({why})"));
                        }
                    };
                    if x == 0 {
                        check(0, "x = 0");
                        continue;
                    }
                    // T in (lo_t, hi_t].
                    let hi_t = x as i128 * pm;
                    let lo_t = hi_t - x as i128;
                    for k in lo_t.div_euclid(big_g)..=hi_t.div_euclid(big_g) {
                        let kg = k * big_g;
                        if kg > lo_t && kg <= hi_t {
                            let ku = k as u64;
                            check((ku >> s) | (ku & ((1 << s) - 1) != 0) as u64, "exact");
                        }
                        let left = (kg + lw).max(lo_t);
                        let right = (kg + big_g - 2 * lw).min(hi_t);
                        if left < right {
                            check(((k as u64) >> s) | 1, "inexact");
                        }
                    }
                }
            }
        }
    }
    (cases, fails)
}

/// Lemma S cross-check: Go's shortFloat instantiated for a small IEEE format
/// agrees with the coarsest-grid rule (Ryu/Schubfach's, which lemma S proves
/// without the "at least 10" premise) on every finite nonzero bit pattern.
pub fn small_format(tab: &[(u64, u64)], f: &Format) -> (u64, Vec<String>) {
    let g = go_of(f);
    let mut fails = Vec::new();
    let mut n = 0;
    for bits in 1..(1u64 << (f.exp_bits + f.frac_bits)) {
        if let crate::format::Class::Finite { c, q, narrow_below, .. } = f.decode(bits) {
            n += 1;
            let got = go::shortest(tab, &g, bits);
            let want = reference::coarsest_grid(c, q, narrow_below);
            if got != want && fails.len() < 10 {
                fails.push(format!("{} {bits:#x}: Go model {} coarsest grid {}", f.name, dec(got), dec(want)));
            }
        }
    }
    (n, fails)
}

fn xorshift(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}

/// Lemma P cross-checks: rounding midpoints and their neighbours, every
/// shortest output of a sample of bit patterns read back, and seeded random
/// `(d, p)` against the big-integer rounding. Returns cases and failures.
pub fn parse_tests(tab: &[(u64, u64)], f: &Format, random: u64) -> (u64, Vec<String>) {
    let g = go_of(f);
    let mb = f.frac_bits as i64;
    let mut fails = Vec::new();
    let mut n = 0u64;
    let mut check = |d: u64, p: i64, fails: &mut Vec<String>| {
        if d == 0 {
            return;
        }
        n += 1;
        let got = go::parse_float(tab, &g, d, p);
        let want = round_decimal(f, d, p);
        if got != want && fails.len() < 10 {
            fails.push(format!("{} parse {d}e{p}: Go model {:#x}/{} reference {:#x}/{}", f.name, got.0, got.1, want.0, want.1));
        }
    };
    let mut seed = 0x9e37_79b9_7f4a_7c15u64 ^ f.frac_bits as u64;
    // Midpoints (2m+1) * 2^(q-1) written exactly as d * 10^p, with d and
    // d +- 1, and the same values with trailing zeros moved into d.
    for q in -20i64..=40 {
        let mants = [1u64 << mb, (1 << mb) + 1, (1 << (mb + 1)) - 1, (1 << (mb + 1)) - 2, (1 << mb) | (xorshift(&mut seed) >> (64 - mb))];
        for m in mants {
            let mid = 2 * m as u128 + 1;
            let (d, p) = if q >= 1 {
                (mid.checked_shl((q - 1) as u32).filter(|v| *v < 1 << 64), 0)
            } else {
                (mid.checked_mul(5u128.pow((1 - q) as u32)).filter(|v| *v < 1 << 64), q - 1)
            };
            let Some(d) = d else { continue };
            let d = d as u64;
            for dd in [d - 1, d, d + 1] {
                check(dd, p, &mut fails);
                let (mut x, mut pp) = (dd as u128, p);
                while x * 10 < 1 << 64 {
                    x *= 10;
                    pp -= 1;
                    check(x as u64, pp, &mut fails);
                }
            }
        }
    }
    // Shortest outputs of a sample of bit patterns read back to the same bits.
    let mut n2 = 0u64;
    for r in 0..(1u64 << f.exp_bits) - 1 {
        for frac in [0, 1, 2, (1 << mb) - 1, xorshift(&mut seed) & ((1 << mb) - 1)] {
            let bits = r << mb | frac;
            if bits == 0 {
                continue;
            }
            let dd = go::shortest(tab, &g, bits);
            let got = go::parse_float(tab, &g, dd.digits, dd.exp as i64);
            n2 += 1;
            if got != (bits, false) && fails.len() < 10 {
                fails.push(format!("{} bits {bits:#x}: shortest {} reads back as {:#x}", f.name, dec(dd), got.0));
            }
        }
    }
    // Seeded random d (random length) and p over Go's call range.
    let (p0, p1) = parse_p_range(f);
    for _ in 0..random {
        let len = 1 + xorshift(&mut seed) % 64;
        let d = xorshift(&mut seed) >> (64 - len) | 1 << (len - 1);
        let p = p0 + (xorshift(&mut seed) % (p1 - p0 + 1) as u64) as i64;
        check(d, p, &mut fails);
    }
    (n + n2, fails)
}

pub const FORMATS: [(&str, Format); 2] = [("f64", F64), ("f32", F32)];

#[cfg(feature = "std")]
pub use cli::run;

#[cfg(feature = "std")]
mod cli {
    use super::*;
    use std::time::Instant;

    fn threads() -> usize {
        std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4)
    }

    /// Run `jobs` on worker threads, results in job order.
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

    pub fn derive_format(tab: &[(u64, u64)], f: &Format) -> (String, Vec<String>) {
        let mut tf = Vec::new();
        let t = table_line(tab, &mut tf);
        let secs = par(format_plan(f), |(r, l)| format_section(tab, f, r, l));
        let irr = par((2..(1u64 << f.exp_bits) - 1).collect(), |r| {
            let mut fl = Vec::new();
            let l = irregular_line(tab, f, r, &mut fl);
            (l, fl)
        });
        let mut irr_f = Vec::new();
        let irr_lines = irr.into_iter().map(|(l, fl)| {
            irr_f.extend(fl);
            l
        });
        let irr_lines: Vec<String> = irr_lines.collect();
        let (text, mut fails) = assemble(header("shortest-output", f), t, secs, irr_lines);
        fails.extend(tf);
        fails.extend(irr_f);
        (text, fails)
    }

    pub fn derive_parse(tab: &[(u64, u64)], f: &Format) -> (String, Vec<String>) {
        let mut tf = Vec::new();
        let t = table_line(tab, &mut tf);
        let (p0, p1) = parse_p_range(f);
        let secs = par((p0..=p1).collect(), |p| parse_section(tab, f, p));
        let (text, mut fails) = assemble(header("parsing", f), t, secs, Vec::new());
        fails.extend(tf);
        (text, fails)
    }

    /// The four certificates: (file name, text, failures).
    pub fn derive_all(tab: &[(u64, u64)]) -> Vec<(String, String, Vec<String>)> {
        let mut out = Vec::new();
        for (name, f) in FORMATS {
            let (t, fl) = derive_format(tab, &f);
            out.push((format!("gouscale_{name}.cert"), t, fl));
            let (t, fl) = derive_parse(tab, &f);
            out.push((format!("gouscale_parse_{name}.cert"), t, fl));
        }
        out
    }

    static QUIET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    fn report(fails: &[String], what: &str) -> bool {
        if !QUIET.load(std::sync::atomic::Ordering::Relaxed) {
            for f in fails.iter().take(10) {
                eprintln!("  {what}: {f}");
            }
        }
        fails.is_empty()
    }

    /// Lemma U exhaustively for w = 2..=wmax.
    pub fn lemma_gate(wmax: u32, quiet: bool) -> bool {
        let t = Instant::now();
        let res = par((2..=wmax).collect(), lemma_u);
        let cases: u64 = res.iter().map(|r| r.0).sum();
        let fails: Vec<String> = res.into_iter().flat_map(|r| r.1).collect();
        let ok = report(&fails, "lemma U");
        if ok && !quiet {
            println!("gate: lemma U holds for every case at w = 2..={wmax} ({cases} cases, {:.1} s)", t.elapsed().as_secs_f64());
        }
        ok
    }

    /// Lemma S cross-check on f16, bf16 and e5m2.
    pub fn small_gate(tab: &[(u64, u64)], quiet: bool) -> bool {
        let t = Instant::now();
        let smalls = par(vec![crate::format::F16, crate::format::BF16, crate::format::E5M2], |f| small_format(tab, &f));
        let n: u64 = smalls.iter().map(|r| r.0).sum();
        let fails: Vec<String> = smalls.into_iter().flat_map(|r| r.1).collect();
        let ok = report(&fails, "lemma S (small formats)");
        if ok && !quiet {
            println!("gate: Go shortFloat on f16, bf16, e5m2 = coarsest-grid rule on all {n} finite values ({:.1} s)", t.elapsed().as_secs_f64());
        }
        ok
    }

    /// Lemma P cross-checks.
    pub fn parse_gate(tab: &[(u64, u64)], random: u64, quiet: bool) -> bool {
        let t = Instant::now();
        let res = par(vec![F64, F32], |f| parse_tests(tab, &f, random));
        let n: u64 = res.iter().map(|r| r.0).sum();
        let fails: Vec<String> = res.into_iter().flat_map(|r| r.1).collect();
        let ok = report(&fails, "lemma P (parse cross-checks)");
        if ok && !quiet {
            println!("gate: Go parseFloat model = big-integer rounding on {n} midpoint, read-back and random cases ({:.1} s)", t.elapsed().as_secs_f64());
        }
        ok
    }

    fn certs_match(tab: &[(u64, u64)], dir: &str, quiet: bool) -> bool {
        let mut ok = true;
        for (name, text, fails) in derive_all(tab) {
            if !report(&fails, &name) {
                ok = false;
                if quiet {
                    return false;
                }
                continue;
            }
            let path = format!("{dir}/{name}");
            match std::fs::read_to_string(&path) {
                Ok(stored) if stored == text => {
                    if !quiet {
                        let summary = text.lines().last().unwrap_or("");
                        println!("gate: {name} re-derived byte for byte ({summary})");
                    }
                }
                Ok(_) => {
                    if !quiet {
                        eprintln!("{path}: differs from the derivation");
                    }
                    ok = false;
                }
                Err(e) => {
                    eprintln!("{path}: {e}");
                    ok = false;
                }
            }
        }
        ok
    }

    /// The f32 end-to-end check: Go's shortFloat model against the
    /// certified zmij model on all 2^32 bit patterns (finite nonzero).
    fn f32_all(tab: &[(u64, u64)], digest_out: Option<&str>) -> bool {
        let t = Instant::now();
        let g = go::GO_F32;
        // Positive patterns only (the sign does not reach shortFloat).
        let chunks: Vec<u64> = (0..128).collect();
        let res = par(chunks, |c| {
            let mut bad = Vec::new();
            let mut n = 0u64;
            // FNV-1a 64 over "<digits>e<exp>\n" per chunk, as the Go oracle
            // (research/floatproof/gouscale/go) computes it from the real strconv.
            let mut h: u64 = 14695981039346656037;
            for low in 0..(1u64 << 24) {
                let mag = c << 24 | low;
                if mag == 0 || mag >= 0x7f80_0000 {
                    continue;
                }
                n += 1;
                let got = go::shortest(tab, &g, mag);
                let (want, _) = crate::zmij::interpret(crate::zmij::to_decimal_bits(crate::zmij::Width::F32, mag));
                if got != want && bad.len() < 3 {
                    bad.push(format!("f32 {mag:#x}: Go model {} certified zmij model {}", dec(got), dec(want)));
                }
                for b in format!("{}e{}\n", got.digits, got.exp).bytes() {
                    h ^= b as u64;
                    h = h.wrapping_mul(1099511628211);
                }
            }
            (n, bad, h)
        });
        let n: u64 = res.iter().map(|r| r.0).sum();
        if let Some(path) = digest_out {
            let text: String = res.iter().enumerate().map(|(c, r)| format!("{c} {:016x}\n", r.2)).collect();
            std::fs::write(path, text).expect("write digest");
        }
        let bad: Vec<String> = res.into_iter().flat_map(|r| r.1).collect();
        let ok = report(&bad, "f32 all");
        if ok {
            println!("gate: Go shortFloat model = certified zmij f32 model on all {n} finite nonzero f32 ({:.0} s)", t.elapsed().as_secs_f64());
        }
        ok
    }

    pub fn run(args: &[String]) -> bool {
        let tab = go::table();
        let dir = args.get(1).map(String::as_str).unwrap_or("proofs");
        match args.first().map(String::as_str) {
            Some("gen") => {
                let mut ok = true;
                for (name, text, fails) in derive_all(&tab) {
                    ok &= report(&fails, &name);
                    std::fs::write(format!("{dir}/{name}"), &text).expect("write");
                    println!("wrote {dir}/{name}: {}", text.lines().last().unwrap_or(""));
                }
                ok
            }
            Some("check") => {
                let t = Instant::now();
                let ok = certs_match(&tab, dir, false);
                println!("gate: gouscale certificates checked in {:.1} s", t.elapsed().as_secs_f64());
                ok && lemma_gate(8, false) && small_gate(&tab, false) && parse_gate(&tab, 200_000, false)
            }
            Some("f32-all") => f32_all(&tab, args.get(1).map(String::as_str)),
            Some("random") => {
                // Seeded random inputs with the model's outputs, for the
                // real-Go oracle: printing of random bit patterns, reading
                // back of each output, and parsing of random (d, p).
                let n: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1_000_000);
                let mut seed = 0x2545_f491_4f6c_dd1du64;
                let mut out = String::new();
                for (name, f) in FORMATS {
                    let g = go_of(&f);
                    let width_bits = f.exp_bits + f.frac_bits;
                    let (p0, p1) = parse_p_range(&f);
                    let mut k = 0;
                    while k < n {
                        let bits = xorshift(&mut seed) & ((1u64 << width_bits) - 1);
                        if bits == 0 || bits >> f.frac_bits == (1 << f.exp_bits) - 1 {
                            continue;
                        }
                        k += 1;
                        let d = go::shortest(&tab, &g, bits);
                        let _ = writeln!(out, "f {name} {bits:x} {}", dec(d));
                        let (pb, ovf) = go::parse_float(&tab, &g, d.digits, d.exp as i64);
                        let _ = writeln!(out, "p {name} {} {} {pb:x}{}", d.digits, d.exp, if ovf { " range" } else { "" });
                        let len = 1 + xorshift(&mut seed) % 64;
                        let dd = xorshift(&mut seed) >> (64 - len) | 1 << (len - 1);
                        // Go reads at most 19 digits exactly; keep d below 10^19.
                        let dd = if dd >= 10_000_000_000_000_000_000 { dd / 10 } else { dd };
                        let p = p0 + (xorshift(&mut seed) % (p1 - p0 + 1) as u64) as i64;
                        let (pb, ovf) = go::parse_float(&tab, &g, dd, p);
                        let _ = writeln!(out, "p {name} {dd} {p} {pb:x}{}", if ovf { " range" } else { "" });
                    }
                }
                print!("{out}");
                true
            }
            Some("mutate") => {
                QUIET.store(true, std::sync::atomic::Ordering::Relaxed);
                let mut ok = true;
                for (i, what) in go::MUTATIONS.iter().enumerate() {
                    go::MUTATION.store(i as u8 + 1, core::sync::atomic::Ordering::Relaxed);
                    let tab = go::table();
                    let t = Instant::now();
                    // Every gate runs, so the table in GOUSCALE.md shows which
                    // of them reject each defect.
                    let verdicts = [
                        ("lemma U", lemma_gate(6, true)),
                        ("small formats", small_gate(&tab, true)),
                        ("parse checks", parse_gate(&tab, 20_000, true)),
                        ("certificates", certs_match(&tab, dir, true)),
                    ];
                    let by: Vec<&str> = verdicts.iter().filter(|v| !v.1).map(|v| v.0).collect();
                    if by.is_empty() {
                        println!("NOT CAUGHT: mutation {}: {what}", i + 1);
                        ok = false;
                    } else {
                        println!("gate: mutation {} ({what}) rejected by: {} ({:.1} s)", i + 1, by.join(", "), t.elapsed().as_secs_f64());
                    }
                }
                go::MUTATION.store(0, core::sync::atomic::Ordering::Relaxed);
                ok
            }
            Some("values") => {
                // Every input the certificates name, for the real-Go harness:
                // "f <width> <bits hex> <digits>e<exp>" and "p <width> <d> <p> <bits hex>".
                for (name, f) in FORMATS {
                    for kind in ["", "parse_"] {
                        let path = format!("{dir}/gouscale_{kind}{name}.cert");
                        let text = std::fs::read_to_string(&path).expect("read cert");
                        for l in text.lines() {
                            let w: Vec<&str> = l.split_whitespace().collect();
                            match (kind, w.first().copied()) {
                                ("", Some("X")) => {
                                    let sig = u64::from_str_radix(w[2], 16).unwrap();
                                    let mb = f.frac_bits;
                                    let bits = if w[1].starts_with("sub") { sig } else { w[1].parse::<u64>().unwrap() << mb | (sig - (1 << mb)) };
                                    println!("f {name} {bits:x} {}", w[3]);
                                }
                                ("", Some("I")) => {
                                    let r: u64 = w[1].parse().unwrap();
                                    println!("f {name} {:x} {}", r << f.frac_bits, w[3]);
                                }
                                ("parse_", Some("X")) => {
                                    let d = u64::from_str_radix(&w[2][2..], 16).unwrap();
                                    println!("p {name} {d} {} {}", w[1], w[3..].join(" "));
                                }
                                ("parse_", Some("D")) => {
                                    // The inputs whose uscale call sits in a window:
                                    // d = x (normal path, all bit lengths share x; the
                                    // odd part of x is the shortest d) or d = j.
                                    let p: i64 = w[1].parse().unwrap();
                                    let v = w.iter().find(|t| t.starts_with("x=") || t.starts_with("j=")).unwrap();
                                    let x = u64::from_str_radix(&v[2..], 16).unwrap();
                                    let ds = if v.starts_with("x=") { vec![x, x >> x.trailing_zeros()] } else { vec![x] };
                                    for d in ds {
                                        let (b, ovf) = round_decimal(&f, d, p);
                                        println!("p {name} {d} {p} {b:x}{}", if ovf { " range" } else { "" });
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
                true
            }
            _ => {
                eprintln!("usage: floatproof gouscale-cert gen|check|mutate|values [DIR] | f32-all [DIGEST] | random [N]");
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lemma_u_small_words() {
        for w in 2..=5 {
            let (n, f) = lemma_u(w);
            assert!(n > 0);
            assert!(f.is_empty(), "{f:?}");
        }
    }

    #[test]
    fn round_decimal_matches_std() {
        for (d, p) in [(1u64, 0i64), (17976931348623157, 292), (5, -324), (2, -324), (24703282292062328, -340), (123456789, -20)] {
            let s = format!("{d}e{p}");
            assert_eq!(round_decimal(&F64, d, p), (s.parse::<f64>().unwrap().to_bits(), false), "{s}");
            assert_eq!(round_decimal(&F32, d, p).0, s.parse::<f32>().unwrap().to_bits() as u64, "{s}");
        }
        assert!(round_decimal(&F64, 18, 307).1);
    }

    #[test]
    fn a_few_sections() {
        let tab = go::table();
        for (r, l) in [(1u64, 0u32), (1023, 0), (2046, 0), (0, 1), (0, 52)] {
            let (lines, fails) = format_section(&tab, &F64, r, l);
            assert!(fails.is_empty(), "{fails:?}");
            assert!(lines[0].starts_with('E'));
        }
        for p in [-345i64, -330, -1, 0, 30, 310] {
            let (_, fails) = parse_section(&tab, &F64, p);
            assert!(fails.is_empty(), "{fails:?}");
        }
    }
}
