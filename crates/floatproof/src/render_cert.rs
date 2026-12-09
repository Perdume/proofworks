//! Rendering certificate: the text zmij 1.0.23's writer produces from a
//! `to_decimal` result, class by class (PROOF.md section 7).
//!
//! zmij's `write` turns `ToDecimalResult { sig, exp, last_digit,
//! has_last_digit }` into text in two steps: `to_digits` converts `sig` into
//! zero-padded ASCII digits and counts them up to the last nonzero one, then a
//! fixed sequence of byte moves places those digits, the last digit, zeros,
//! `.`, `e`, the sign and the exponent. Every branch of the second step tests
//! only the *class* of the input:
//!
//! * `c`: the number of digits of `sig` (15 or 16 for f64, 6 to 8 for f32);
//! * `l`: `has_last_digit`;
//! * `m`: when `l = 0`, the digits of `sig` up to its last nonzero one;
//! * `E`: the scientific exponent, `exp + c`.
//!
//! So within a class every output byte is a constant or a copy of one input
//! digit. The certificate lists, for every class, that output as a template:
//! `A`, `B`, ... stand for the significant digits `d1 d2 ...` of the value
//! (`n = c + 1` of them when `l = 1`, else `m`), everything else is literal.
//!
//! A template is derived by running a writer on a few digit vectors of the
//! class that are *separating*: every free digit position takes at least two
//! values and every two free positions differ in some vector. For a writer
//! whose output in the class is copy-or-constant, agreeing on a separating
//! set means agreeing on every input of the class. [`derive`] does this for
//! any writer: [`spec_writer`] (floatproof's [`crate::render::zmij_style`],
//! written from zmij's format rules), the real zmij code compiled from the
//! pinned crate (research/floatproof/link), and `tools/check_render.py` builds
//! the same text straight from the written rules. All three must agree byte
//! for byte with `proofs/zmij_render.cert`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use crate::bigint::Big;
use crate::cert::plan;
use crate::reference::ratio;
use crate::render::{Buf, zmij_style};
use crate::zmij::{Raw, Regular, Width, interpret};

/// What a width's writer accepts.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub width: Width,
    pub name: &'static str,
    /// Digit counts of `sig` that reach the writer.
    pub counts: &'static [u32],
    /// Scientific exponents of finite nonzero values.
    pub e_min: i32,
    pub e_max: i32,
    /// zmij's `FIXED_DEC_EXP`.
    pub fixed: (i32, i32),
}

pub const F64_LAYOUT: Layout = Layout { width: Width::F64, name: "f64", counts: &[15, 16], e_min: -324, e_max: 308, fixed: (-5, 15) };
pub const F32_LAYOUT: Layout = Layout { width: Width::F32, name: "f32", counts: &[6, 7, 8], e_min: -45, e_max: 38, fixed: (-6, 12) };

/// One writer class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Class {
    pub c: u32,
    pub last: bool,
    /// Digits of `sig` up to the last nonzero one (`c` when `last`).
    pub m: u32,
    pub e: i32,
}

impl Class {
    /// Significant digits of the value.
    pub fn n(&self) -> u32 {
        if self.last { self.c + 1 } else { self.m }
    }

    /// Values a digit position may take: positions `0..c` are the digits of
    /// `sig`, position `c` is `last_digit`. `None` for a position forced to 0.
    pub fn domain(&self, pos: u32) -> Option<(u8, u8)> {
        if pos == self.c {
            // A written last digit is 1..=9 (the zmij certificate checks it);
            // an unwritten one is whatever to_decimal computed, at most 10.
            return Some(if self.last { (1, 9) } else { (0, 10) });
        }
        if pos == 0 {
            return Some((1, 9));
        }
        if self.last || pos + 1 < self.m {
            return Some((0, 9));
        }
        if pos + 1 == self.m { Some((1, 9)) } else { None }
    }

    /// The significant-digit index of a position, if it is significant.
    pub fn significant(&self, pos: u32) -> Option<u32> {
        if pos < self.c && (self.last || pos < self.m) {
            Some(pos)
        } else if pos == self.c && self.last {
            Some(self.c)
        } else {
            None
        }
    }

    /// `to_decimal`'s result for digits `v[0..c]` and last digit `v[c]`.
    pub fn raw(&self, v: &[u8]) -> Raw {
        let mut sig = 0u64;
        for &d in &v[..self.c as usize] {
            sig = sig * 10 + d as u64;
        }
        Raw { sig, exp: self.e - self.c as i32, last_digit: v[self.c as usize], has_last_digit: self.last }
    }
}

/// Every class of a layout, in certificate order (E, then c, then l, then m).
pub fn classes(l: &Layout) -> Vec<Class> {
    let mut v = Vec::new();
    for e in l.e_min..=l.e_max {
        for &c in l.counts {
            for m in 1..=c {
                v.push(Class { c, last: false, m, e });
            }
            v.push(Class { c, last: true, m: c, e });
        }
    }
    v
}

fn xorshift(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}

/// Is a set of digit vectors separating for the free positions of a class?
pub fn separating(cl: &Class, vs: &[Vec<u8>]) -> bool {
    let free: Vec<u32> = (0..=cl.c).filter(|&p| cl.domain(p).is_some()).collect();
    for &p in &free {
        if vs.iter().all(|v| v[p as usize] == vs[0][p as usize]) {
            return false;
        }
    }
    for (i, &p) in free.iter().enumerate() {
        for &q in &free[i + 1..] {
            if vs.iter().all(|v| v[p as usize] == v[q as usize]) {
                return false;
            }
        }
    }
    true
}

/// A separating set of digit vectors for a class (deterministic: seeded by
/// the class shape, the same for every exponent). Each vector has `c + 1`
/// entries: the digits of `sig`, then `last_digit`.
pub fn vectors(cl: &Class) -> Vec<Vec<u8>> {
    let mut seed = 0x9e37_79b9_7f4a_7c15u64 ^ ((cl.c as u64) << 40) ^ ((cl.last as u64) << 32) ^ cl.m as u64;
    let mut vs: Vec<Vec<u8>> = Vec::new();
    let draw = |seed: &mut u64| -> Vec<u8> {
        (0..=cl.c)
            .map(|p| match cl.domain(p) {
                Some((lo, hi)) => lo + (xorshift(seed) % (hi - lo + 1) as u64) as u8,
                None => 0,
            })
            .collect()
    };
    for _ in 0..4 {
        vs.push(draw(&mut seed));
    }
    while !separating(cl, &vs) {
        vs.push(draw(&mut seed));
        assert!(vs.len() < 64, "no separating set");
    }
    vs
}

/// Turn the outputs of a writer on a separating set into a template, or say
/// why the outputs are not copy-or-constant.
pub fn template(cl: &Class, vs: &[Vec<u8>], outs: &[Vec<u8>]) -> Result<String, String> {
    let len = outs[0].len();
    if outs.iter().any(|o| o.len() != len) {
        return Err(format!("output length depends on the digits: {:?}", outs.iter().map(|o| o.len()).collect::<Vec<_>>()));
    }
    let mut t = String::new();
    for b in 0..len {
        let col: Vec<u8> = outs.iter().map(|o| o[b]).collect();
        let copy = (0..=cl.c).filter(|&p| cl.domain(p).is_some()).find(|&p| vs.iter().zip(&col).all(|(v, &o)| o == b'0' + v[p as usize]));
        match copy {
            Some(p) => match cl.significant(p) {
                Some(i) => t.push((b'A' + i as u8) as char),
                None => return Err(format!("byte {b} copies the unwritten last digit")),
            },
            None if col.iter().all(|&x| x == col[0]) => {
                let x = col[0];
                if !x.is_ascii_graphic() || x.is_ascii_uppercase() {
                    return Err(format!("byte {b} is the constant {x:#04x}"));
                }
                t.push(x as char);
            }
            None => return Err(format!("byte {b} is neither a constant nor a copy of one digit: {col:?}")),
        }
    }
    Ok(t)
}

/// floatproof's own writer: the zmij format rules applied to the value that
/// `to_decimal`'s result stands for.
pub fn spec_writer(l: &Layout) -> impl Fn(bool, &Raw) -> Vec<u8> {
    let fixed = l.fixed;
    move |neg, raw| {
        let (d, defect) = interpret(*raw);
        assert!(defect.is_none(), "class domain produced {raw:?}");
        let mut b = Buf::new();
        zmij_style(&mut b, neg, d.digits, d.exp, fixed).unwrap();
        b.as_str().as_bytes().to_vec()
    }
}

/// The result of deriving one width's certificate with some writer.
pub struct Derived {
    pub text: String,
    pub failures: Vec<String>,
    /// Writer calls made.
    pub runs: u64,
}

/// Classes per layout and how many print positionally.
fn summary(l: &Layout, cls: &[Class]) -> String {
    let pos = cls.iter().filter(|c| c.e >= l.fixed.0 && c.e <= l.fixed.1).count();
    format!("{}: {} classes (digit counts {:?}, E {}..={}), {} positional, {} scientific", l.name, cls.len(), l.counts, l.e_min, l.e_max, pos, cls.len() - pos)
}

/// Derive the certificate lines of one layout with `writer(neg, raw)`. Both
/// signs are run; a negative output must be `-` and the positive one.
pub fn derive(l: &Layout, writer: &dyn Fn(bool, &Raw) -> Vec<u8>) -> Derived {
    let cls = classes(l);
    let mut d = derive_classes(l, &cls, writer);
    let _ = writeln!(d.text, "T {}", summary(l, &cls));
    d
}

/// [`derive`] over a given list of classes, without the summary line.
pub fn derive_classes(l: &Layout, cls: &[Class], writer: &dyn Fn(bool, &Raw) -> Vec<u8>) -> Derived {
    let mut text = String::new();
    let mut failures = Vec::new();
    let mut runs = 0u64;
    for cl in cls {
        let vs = vectors(cl);
        let outs: Vec<Vec<u8>> = vs.iter().map(|v| writer(false, &cl.raw(v))).collect();
        for (v, o) in vs.iter().zip(&outs) {
            let neg = writer(true, &cl.raw(v));
            if neg.first() != Some(&b'-') || neg[1..] != o[..] {
                failures.push(format!("{} {cl:?}: negative output is not '-' + positive output", l.name));
            }
        }
        runs += 2 * vs.len() as u64;
        let t = match template(cl, &vs, &outs) {
            Ok(t) => t,
            Err(e) => {
                failures.push(format!("{} {cl:?}: {e}", l.name));
                String::from("FAIL")
            }
        };
        let _ = writeln!(text, "{} {} {} {} {} {t}", l.name, cl.c, cl.last as u8, cl.m, cl.e);
    }
    Derived { text, failures, runs }
}

/// What reaches `write()`'s subnormal branch, before its normalisation loop
/// (PROOF.md section 7, lemma N): `to_decimal(bin_sig, 1, true)` for `bin_sig`
/// in `1..2^F` returns `sig = integral` with at most `cmax` digits (0 digits
/// when the value is its last digit alone) and `exp = k`.
#[derive(Clone, Copy, Debug)]
pub struct SubDomain {
    pub k: i32,
    /// Largest integral of the section (`n + 1` for the largest significand).
    pub hi: u64,
    pub cmax: u32,
}

pub fn sub_domain(l: &Layout) -> SubDomain {
    let (raw, _, s_hi, tag) = plan(l.width).swap_remove(0);
    assert_eq!(tag, "sub");
    let reg = Regular::new(l.width, raw);
    let (nn, dd) = ratio(&Big::one(), reg.bin_exp, -(reg.dec_exp + 1));
    let hi = Big::from_u64(s_hi).mul(&nn).div(&dd).to_u64().unwrap() + 1;
    SubDomain { k: reg.dec_exp, hi, cmax: hi.ilog10() + 1 }
}

/// The classes of `to_decimal` results that the subnormal branch receives:
/// `c` in `0..=cmax` digits of `sig` (`c = 0`: `sig = 0` and a written last
/// digit), and `E = k + c`. Normalisation then moves each of them into one
/// class of [`classes`].
pub fn sub_classes(l: &Layout) -> Vec<Class> {
    let d = sub_domain(l);
    let mut v = Vec::new();
    for c in 0..=d.cmax {
        let e = d.k + c as i32;
        for m in 1..=c {
            v.push(Class { c, last: false, m, e });
        }
        v.push(Class { c, last: true, m: c, e });
    }
    v
}

/// The certificate header (identical for every derivation).
pub const HEADER: &str = "\
# floatproof rendering certificate v1: zmij 1.0.23 write() after to_decimal (serde_json 1.0.157)
# crates.io zmij-1.0.23.crate sha256 29666d0abbfad1e3dc4dcf6144730dd3a3ab225bbbdac83319345b1b44ccfc1b
# One line per writer class: width, c (digits of sig), l (has_last_digit), m (digits of sig up
# to its last nonzero one), E (scientific exponent), and the text written for a positive value.
# A, B, C, ... are the significant digits d1 d2 d3 ... of the value; everything else is literal.
# A negative value is '-' followed by the same text. See PROOF.md section 7.
";

/// The whole certificate text from floatproof's writer.
pub fn spec_certificate() -> (String, Vec<String>, u64) {
    let mut text = String::from(HEADER);
    let mut failures = Vec::new();
    let mut runs = 0;
    for l in [F64_LAYOUT, F32_LAYOUT] {
        let w = spec_writer(&l);
        let d = derive(&l, &w);
        text.push_str(&d.text);
        failures.extend(d.failures);
        runs += d.runs;
    }
    (text, failures, runs)
}

/// Domain facts the certificate relies on, checked for every regular section of
/// the zmij certificate plan: the integral `to_decimal` returns (before or
/// after rounding up) has a digit count in the layout's `counts`, and the
/// scientific exponent `k + c` lies in `e_min..=e_max`. Returns failures.
pub fn domain_check(l: &Layout) -> (Vec<String>, String) {
    let mut failures = Vec::new();
    let (mut smin, mut smax) = (u64::MAX, 0u64);
    let (mut emin, mut emax) = (i32::MAX, i32::MIN);
    let mut sections = 0;
    for (raw, s_lo, s_hi, tag) in plan(l.width) {
        if tag == "sub" {
            continue; // normalised by write() first: PROOF.md section 7, lemma N
        }
        sections += 1;
        let reg = Regular::new(l.width, raw);
        // integral = n or n + 1 with n = floor(sig * 2^e / 10^(k+1)), sig in
        // [s_lo, s_hi] (the power of two at s_lo - 1 takes the irregular path,
        // whose 2,046 + 254 values are run end to end instead).
        let (nn, dd) = ratio(&Big::one(), reg.bin_exp, -(reg.dec_exp + 1));
        let lo = Big::from_u64(s_lo).mul(&nn).div(&dd).to_u64().unwrap();
        let hi = Big::from_u64(s_hi).mul(&nn).div(&dd).to_u64().unwrap() + 1;
        smin = smin.min(lo);
        smax = smax.max(hi);
        for s in [lo, hi] {
            let c = if s == 0 { 0 } else { s.ilog10() + 1 };
            if !l.counts.contains(&c) {
                failures.push(format!("{} raw {raw}: integral {s} has {c} digits", l.name));
            }
        }
        // write(): dec_exp = k + MAX_DIGITS10 - 2 + has_extra_digit (- 1 when an f32
        // sig below 10^6 is widened), which is k + c.
        for &c in l.counts {
            if c >= lo.ilog10() + 1 && c <= hi.ilog10() + 1 {
                let e = reg.dec_exp + c as i32;
                emin = emin.min(e);
                emax = emax.max(e);
            }
        }
    }
    if emin < l.e_min || emax > l.e_max {
        failures.push(format!("{}: exponent range {emin}..={emax} outside the certificate", l.name));
    }
    let sd = sub_domain(l);
    let note = format!(
        "{}: {sections} regular sections, integral in {smin}..={smax}, k + c in {emin}..={emax}; subnormal section: integral 0..={} \
         (at most {} digits), k + c in {}..={}",
        l.name,
        sd.hi,
        sd.cmax,
        sd.k,
        sd.k + sd.cmax as i32
    );
    (failures, note)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vectors_separate_and_templates_read_back() {
        for l in [F64_LAYOUT, F32_LAYOUT] {
            let w = spec_writer(&l);
            for cl in classes(&l).into_iter().step_by(37) {
                let vs = vectors(&cl);
                assert!(separating(&cl, &vs));
                let outs: Vec<Vec<u8>> = vs.iter().map(|v| w(false, &cl.raw(v))).collect();
                let t = template(&cl, &vs, &outs).unwrap();
                // Substituting the digits back into the template gives the output.
                for (v, o) in vs.iter().zip(&outs) {
                    let sig: Vec<u8> = (0..=cl.c).filter_map(|p| cl.significant(p).map(|_| b'0' + v[p as usize])).collect();
                    let s: Vec<u8> = t.bytes().map(|b| if b.is_ascii_uppercase() { sig[(b - b'A') as usize] } else { b }).collect();
                    assert_eq!(&s, o, "{cl:?} {t}");
                }
            }
        }
    }

    #[test]
    fn a_non_copy_writer_is_rejected() {
        let cl = Class { c: 16, last: false, m: 5, e: 3 };
        let vs = vectors(&cl);
        // Writes the digit sum: depends on the digits but copies none of them.
        let outs: Vec<Vec<u8>> = vs.iter().map(|v| alloc::vec![b'0' + v.iter().map(|&d| d as u32).sum::<u32>() as u8 % 10]).collect();
        assert!(template(&cl, &vs, &outs).is_err());
    }
}
