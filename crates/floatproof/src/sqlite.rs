//! Integer model of SQLite 3.55.0's binary64 <-> text conversions (the
//! amalgamation `sqlite3.c` of 2026-12-07, source id `c63252be05…`, SHA-256
//! `d16663a4…1df5a`; pinned by `research/floatproof/sqlite/fetch.sh`).
//!
//! Each function follows the C source line by line with the same integer
//! widths:
//!
//! * `powerOfTen`, `sqlite3Multiply128`, `sqlite3Multiply160`, `pwr10to2`,
//!   `pwr2to10` (src/util.c);
//! * `sqlite3Fp2Convert10` (binary -> decimal scaling, 64-bit power only) and
//!   `sqlite3Fp10Convert2` (decimal -> binary, Russ Cox's unrounded scaling
//!   with a 96-bit power and 32-bit middle words);
//! * `sqlite3FpDecode` (digit generation, the string-level rounding and the
//!   `iRound == 17` shortening that the default REAL -> TEXT conversion uses);
//! * the `etGENERIC` branch of `sqlite3_str_vappendf` (`%!.17g`, which
//!   `vdbeMemRenderNum` uses for `CAST(x AS TEXT)`), and
//! * `sqlite3AtoF` (TEXT -> REAL, used by `CAST(t AS REAL)`).
//!
//! The 128- and 160-bit products are the `SQLITE_USE_UINT128` branches (gcc
//! and clang on x86-64, aarch64, riscv64); the harness also builds the
//! portable branch (`-DSQLITE_DISABLE_INTRINSIC`) and compares. The tables are
//! read from `data/sqlite_pow10.txt`, extracted from the source by
//! `research/floatproof/sqlite/extract_tables.py` and pinned by hash.
//!
//! [`fp10_convert2_w`] is the decimal -> binary scaling for a word of `w1`
//! bits with `w2`-bit middle words (`w1 = 64, w2 = 32` is SQLite's); SQLITE.md
//! proves the window lemma about it for every word size and the gate checks it
//! exhaustively at small sizes.

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU8, Ordering};

/// Injected defect (0 = none). See [`MUTATIONS`].
pub static MUTATION: AtomicU8 = AtomicU8::new(0);

/// The injected defects, numbered from 1.
pub const MUTATIONS: [&str; 8] = [
    "pwr10to2: multiplier 108852 instead of 108853",
    "powerOfTen: aScaleLo[13+5] (1e+135) off by 4",
    "Fp10Convert2: sticky from `mid1-mid2 > 0` instead of `> 1`",
    "Fp10Convert2: drop the borrow `hi -= mid1 < mid2`",
    "Fp2Convert10: n == 18 truncates instead of rounding the last bit",
    "FpDecode: round up at the cut digit on '>' '5' instead of '>=' '5'",
    "FpDecode: accept the shortened digits without the round-trip test",
    "AtoF: drop the decimal exponent of fractional digits (`d--`)",
];

fn mutation() -> u8 {
    MUTATION.load(Ordering::Relaxed)
}

/// The table text (`aBase k hex`, `aScale k hex`, `aScaleLo k hex`, `const name v`).
pub const TABLE_TEXT: &str = include_str!("../data/sqlite_pow10.txt");
pub const POWERSOF10_FIRST: i32 = -348;
pub const POWERSOF10_LAST: i32 = 347;

/// SQLite's three power-of-ten tables.
#[derive(Clone, Debug)]
pub struct Tables {
    pub base: [u64; 27],
    pub scale: [u64; 26],
    pub scale_lo: [u32; 26],
}

/// Parse [`TABLE_TEXT`] (and apply mutation 2).
pub fn tables() -> Tables {
    let mut t = Tables { base: [0; 27], scale: [0; 26], scale_lo: [0; 26] };
    let (mut nb, mut ns, mut nl) = (0, 0, 0);
    for line in TABLE_TEXT.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let f: Vec<&str> = line.split_whitespace().collect();
        match f[0] {
            "aBase" => {
                t.base[f[1].parse::<usize>().unwrap()] = u64::from_str_radix(f[2], 16).unwrap();
                nb += 1;
            }
            "aScale" => {
                t.scale[f[1].parse::<usize>().unwrap()] = u64::from_str_radix(f[2], 16).unwrap();
                ns += 1;
            }
            "aScaleLo" => {
                t.scale_lo[f[1].parse::<usize>().unwrap()] = u32::from_str_radix(f[2], 16).unwrap();
                nl += 1;
            }
            "const" => {
                let v: i64 = f[2].parse().unwrap();
                let want = match f[1] {
                    "POWERSOF10_FIRST" => POWERSOF10_FIRST as i64,
                    "POWERSOF10_LAST" => POWERSOF10_LAST as i64,
                    "pwr10to2" => 108853,
                    "pwr2to10" => 78913,
                    _ => panic!("unknown constant {}", f[1]),
                };
                assert_eq!(v, want, "constant {} in the table file", f[1]);
            }
            _ => panic!("bad table line {line}"),
        }
    }
    assert_eq!((nb, ns, nl), (27, 26, 26), "table sizes");
    if mutation() == 2 {
        t.scale_lo[18] = t.scale_lo[18].wrapping_add(4);
    }
    t
}

/// `sqlite3Multiply128(a, b, &lo)`: `(hi, lo)` of the 128-bit product.
#[inline]
pub fn multiply128(a: u64, b: u64) -> (u64, u64) {
    let r = a as u128 * b as u128;
    ((r >> 64) as u64, r as u64)
}

/// `sqlite3Multiply160(a, aLo, b, &lo)`: the top 64 bits of `(a<<32 | aLo) * b`
/// (a 160-bit product) and the next 32.
#[inline]
pub fn multiply160(a: u64, a_lo: u32, b: u64) -> (u64, u32) {
    let mut r = a as u128 * b as u128;
    r += (a_lo as u128 * b as u128) >> 32;
    ((r >> 64) as u64, ((r >> 32) & 0xffff_ffff) as u32)
}

/// `powerOfTen(p, &lo)`: the top 64 bits of `10^p` (bit 63 set) and the next 32.
pub fn power_of_ten(t: &Tables, p: i32) -> (u64, u32) {
    assert!((POWERSOF10_FIRST..=POWERSOF10_LAST).contains(&p));
    let (g, n);
    if p < 0 {
        if p == -1 {
            return (t.scale[13], t.scale_lo[13]);
        }
        // C division and remainder truncate toward zero, as Rust's do.
        let mut gg = p / 27;
        let mut nn = p % 27;
        if nn != 0 {
            gg -= 1;
            nn += 27;
        }
        g = gg;
        n = nn;
    } else if p < 27 {
        return (t.base[p as usize], 0);
    } else {
        g = p / 27;
        n = p % 27;
    }
    let s = t.scale[(g + 13) as usize];
    if n == 0 {
        return (s, t.scale_lo[(g + 13) as usize]);
    }
    let (mut x, mut lo) = multiply160(s, t.scale_lo[(g + 13) as usize], t.base[n as usize]);
    if x >> 63 == 0 {
        x = x << 1 | ((lo >> 31) & 1) as u64;
        lo = (lo << 1) | 1;
    }
    (x, lo)
}

/// `pwr10to2(p) = floor(p * log2 10)` by SQLite's formula.
pub fn pwr10to2(p: i32) -> i32 {
    let k = if mutation() == 1 { 108852 } else { 108853 };
    (p * k) >> 15
}

/// `pwr2to10(p) = floor(p * log10 2)` by SQLite's formula.
pub fn pwr2to10(p: i32) -> i32 {
    (p * 78913) >> 18
}

/// `sqlite3Fp2Convert10(m, e, n, &d, &p)`: `m * 2^e` (bit 63 of `m` set) as
/// `d * 10^p` with at least `n` digits; returns `(d, p)`.
pub fn fp2_convert10(t: &Tables, m: u64, e: i32, n: i32) -> (u64, i32) {
    assert!((1..=18).contains(&n));
    let p = n - 1 - pwr2to10(e + 63);
    let (mut h, _d1) = multiply128(m, power_of_ten(t, p).0);
    let sh = -(e + pwr10to2(p) + 1);
    assert!(sh - 1 >= 0 && sh <= 63, "Fp2Convert10 shift out of range");
    let d = if n == 18 {
        h >>= sh - 1;
        if mutation() == 5 { h >> 1 } else { (h + ((h << 1) & 2)) >> 1 }
    } else {
        h >> sh
    };
    (d, -p)
}

/// Bits of `+inf`.
pub const INF_BITS: u64 = 0x7ff0_0000_0000_0000;

/// The scaling core of `sqlite3Fp10Convert2` for a word of `w1` bits and
/// middle words of `w2` bits (`2 <= w2 <= w1 <= 64`): `x`, `pm_hi < 2^w1`,
/// `pm_lo < 2^w2`, shift `s < w1`. Returns the unrounded value `u`.
/// SQLite: `w1 = 64`, `w2 = 32`, `x * pm_hi -> (hi, lo)`, `mid1 = lo >> 32`,
/// `mid2 = (x * (pm_lo << 32)) >> 96`.
pub fn uscale_sq(w1: u32, w2: u32, x: u64, pm_hi: u64, pm_lo: u64, s: u32) -> u64 {
    let m1: u128 = if w1 == 64 { u64::MAX as u128 } else { (1u128 << w1) - 1 };
    let m2: u64 = (1u64 << w2) - 1;
    let prod = x as u128 * pm_hi as u128;
    let mut hi = (prod >> w1) as u64;
    let lo = (prod & m1) as u64;
    let mid1 = lo >> (w1 - w2);
    let mut sticky = 1u64;
    let smask = if s == 0 { 0 } else { (1u64 << s) - 1 };
    if hi & smask == 0 {
        let mid2 = ((x as u128 * pm_lo as u128) >> w1) as u64 & m2;
        let diff = mid1.wrapping_sub(mid2) & m2;
        sticky = if mutation() == 3 { (diff > 0) as u64 } else { (diff > 1) as u64 };
        if mutation() != 4 {
            hi = hi.wrapping_sub((mid1 < mid2) as u64) & (m1 as u64);
        }
    }
    (hi >> s) | sticky
}

/// The scaler of one `sqlite3Fp10Convert2` call: `(pm_hi, pm_lo)` after the
/// `pwr10h++; pwr10l = ~pwr10l` adjustment, so `pm = pm_hi*2^32 - pm_lo`.
pub fn scaler(t: &Tables, p: i32) -> (u64, u64) {
    let (mut h, mut l) = power_of_ten(t, p);
    if l != 0 {
        h = h.wrapping_add(1);
        l = !l;
    }
    (h, l as u64)
}

/// Where a `sqlite3Fp10Convert2(d, p)` call goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Path {
    /// `p` below `POWERSOF10_FIRST` or `e >= 1130`: returns 0.
    Zero,
    /// `p` above `POWERSOF10_LAST`: returns infinity.
    Inf,
    /// `e = 53 - b - lp <= 1074`.
    Normal,
    /// `1074 < 53 - b - lp < 1130`: `e` capped to 1074 (subnormal results).
    Capped,
}

/// `(path, e, s)` of a call with a `b`-bit `d`.
pub fn convert2_shape(p: i64, b: u32) -> (Path, i32, i32) {
    if p < POWERSOF10_FIRST as i64 {
        return (Path::Zero, 0, 0);
    }
    if p > POWERSOF10_LAST as i64 {
        return (Path::Inf, 0, 0);
    }
    let lp = pwr10to2(p as i32);
    let mut e = 53 - b as i32 - lp;
    let mut path = Path::Normal;
    if e > 1074 {
        if e >= 1130 {
            return (Path::Zero, e, 0);
        }
        e = 1074;
        path = Path::Capped;
    }
    let s = -(e - (64 - b as i32) + lp + 3);
    (path, e, s)
}

/// `sqlite3Fp10Convert2(d, p)` for `d >= 1`: the bits of the double.
pub fn fp10_convert2(t: &Tables, d: u64, p: i64) -> u64 {
    assert!(d >= 1);
    let b = 64 - d.leading_zeros();
    let (path, mut e, s) = convert2_shape(p, b);
    match path {
        Path::Zero => return 0,
        Path::Inf => return INF_BITS,
        _ => {}
    }
    assert!((0..64).contains(&s), "shift out of range");
    let (pm_hi, pm_lo) = scaler(t, p as i32);
    let x = d << (64 - b);
    let mut u = uscale_sq(64, 32, x, pm_hi, pm_lo, s as u32);
    let adj = (u >= (1u64 << 55) - 2) as u64;
    if adj != 0 {
        u = (u >> adj) | (u & 1);
        e -= adj as i32;
    }
    let mut m = (u + 1 + ((u >> 2) & 1)) >> 2;
    if e <= -972 {
        return INF_BITS;
    }
    if m & (1u64 << 52) != 0 {
        m = (m & !(1u64 << 52)) | (((1075 - e) as u64) << 52);
    }
    m
}

/// The result of `sqlite3FpDecode`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FpDecode {
    /// `sign == '-'`.
    pub neg: bool,
    /// The significant digits (ASCII), `p->n` of them.
    pub digits: Vec<u8>,
    /// `p->iDP`: the value is `0.digits * 10^iDP`.
    pub idp: i32,
    /// `p->isSpecial`: 1 infinity, 2 NaN.
    pub special: u8,
}

/// Decimal of `v > 0` right-aligned in a 21-byte buffer (index 20 is never
/// written, as in C where it is the terminator slot); returns the first index.
fn u64_digits(mut v: u64, buf: &mut [u8; 21]) -> usize {
    let mut i = 20;
    while v >= 10 {
        let kk = v % 100;
        buf[i - 2] = b'0' + (kk / 10) as u8;
        buf[i - 1] = b'0' + (kk % 10) as u8;
        i -= 2;
        v /= 100;
    }
    if v != 0 {
        i -= 1;
        buf[i] = b'0' + v as u8;
    }
    i
}

/// `sqlite3FpDecode(&s, r, iRound, mxRound)` for the bits of `r`.
pub fn fp_decode(t: &Tables, bits: u64, i_round: i32, mx_round: i32) -> FpDecode {
    fp_decode_opt(t, bits, i_round, mx_round, true)
}

/// [`fp_decode`] with the `iRound == 17` shortening switched off when
/// `shorten` is false (the plain 17-digit rounding, for the n-digit counts).
pub fn fp_decode_opt(t: &Tables, bits: u64, mut i_round: i32, mx_round: i32, shorten: bool) -> FpDecode {
    assert!(mx_round > 0);
    let mut r = f64::from_bits(bits);
    let neg;
    if r < 0.0 {
        neg = true;
        r = -r;
    } else if r == 0.0 {
        return FpDecode { neg: false, digits: b"0".to_vec(), idp: 1, special: 0 };
    } else {
        neg = false;
    }
    let mut v = r.to_bits();
    let mut e = ((v >> 52) & 0x7ff) as i32;
    if e == 0x7ff {
        return FpDecode { neg, digits: Vec::new(), idp: 0, special: 1 + (v != INF_BITS) as u8 };
    }
    v &= 0x000f_ffff_ffff_ffff;
    if e == 0 {
        let nn = v.leading_zeros() as i32;
        v <<= nn;
        e = -1074 - nn;
    } else {
        v = (v << 11) | (1u64 << 63);
        e -= 1086;
    }
    let nd = if i_round <= 0 || i_round >= 16 { 18 } else { i_round + 3 };
    let (dv, exp) = fp2_convert10(t, v, e, nd);
    assert!(dv > 0);
    let mut zbuf = [0u8; 21];
    let mut i = u64_digits(dv, &mut zbuf);
    let mut n = 20 - i as i32;
    let mut idp = n + exp;
    if i_round <= 0 {
        i_round = idp - i_round;
        if i_round == 0 && zbuf[i] >= b'5' {
            i_round = 1;
            i -= 1;
            zbuf[i] = b'0';
            n += 1;
            idp += 1;
        }
    }
    let mut z = i;
    if i_round > 0 && (i_round < n || n > mx_round) {
        if i_round > mx_round {
            i_round = mx_round;
        }
        if i_round == 17 && shorten {
            let zz = |k: usize| zbuf[z + k];
            if zz(15) == b'9' && zz(14) == b'9' {
                let mut jj = 14usize;
                while jj > 0 && zz(jj - 1) == b'9' {
                    jj -= 1;
                }
                let v2 = if jj == 0 {
                    1
                } else {
                    let mut v2 = (zz(0) - b'0') as u64;
                    for kk in 1..jj {
                        v2 = v2 * 10 + (zz(kk) - b'0') as u64;
                    }
                    v2 + 1
                };
                if mutation() == 7 || r == f64::from_bits(fp10_convert2(t, v2, (exp + n - jj as i32) as i64)) {
                    i_round = jj as i32 + 1;
                }
            } else if idp >= n || (zz(15) == b'0' && zz(14) == b'0' && zz(13) == b'0') {
                assert!(zz(0) != b'0');
                let mut jj = 13usize;
                while zz(jj - 1) == b'0' {
                    jj -= 1;
                }
                let mut v2 = (zz(0) - b'0') as u64;
                for kk in 1..jj {
                    v2 = v2 * 10 + (zz(kk) - b'0') as u64;
                }
                if mutation() == 7 || r == f64::from_bits(fp10_convert2(t, v2, (exp + n - jj as i32) as i64)) {
                    i_round = jj as i32 + 1;
                }
            }
        }
        n = i_round;
        let cut = zbuf[z + i_round as usize];
        let up = if mutation() == 6 { cut > b'5' } else { cut >= b'5' };
        if up {
            let mut j = i_round as usize - 1;
            loop {
                zbuf[z + j] += 1;
                if zbuf[z + j] <= b'9' {
                    break;
                }
                zbuf[z + j] = b'0';
                if j == 0 {
                    z -= 1;
                    zbuf[z] = b'1';
                    n += 1;
                    idp += 1;
                    break;
                }
                j -= 1;
            }
        }
    }
    assert!(n > 0);
    while zbuf[z + n as usize - 1] == b'0' {
        n -= 1;
        assert!(n > 0);
    }
    FpDecode { neg, digits: zbuf[z..z + n as usize].to_vec(), idp, special: 0 }
}

/// `sqlite3_str_appendf(acc, "%!.*g", precision, r)` (`bang`) or `"%.*g"`:
/// the `etGENERIC` branch of `sqlite3_str_vappendf` without width or flags
/// other than `!`.
pub fn render_g(t: &Tables, bits: u64, precision: i32, bang: bool) -> String {
    let mut precision = if precision < 0 { 6 } else { precision };
    if precision == 0 {
        precision = 1;
    }
    let s = fp_decode(t, bits, precision, if bang { 20 } else { 16 });
    format_g(&s, precision, bang)
}

/// The text of a decode `s` under `%!.*g` / `%.*g` (precision already
/// defaulted and at least 1): the part of `etGENERIC` after `sqlite3FpDecode`.
pub fn format_g(s: &FpDecode, precision: i32, bang: bool) -> String {
    let mut precision = precision;
    let mut out = String::new();
    if s.special != 0 {
        if s.special == 2 {
            return String::from("NaN");
        }
        return String::from(if s.neg { "-Inf" } else { "Inf" });
    }
    if s.neg {
        out.push('-');
    }
    let exp0 = s.idp - 1;
    precision -= 1;
    let flag_rtz = true;
    let etexp = exp0 < -4 || exp0 > precision;
    if !etexp {
        precision -= exp0;
    }
    let mut e2 = if etexp { 0 } else { s.idp - 1 };
    let flag_dp = precision > 0 || bang;
    let sn = s.digits.len() as i32;
    let mut j = 0i32;
    if e2 < 0 {
        out.push('0');
    } else {
        j = (e2 + 1).min(sn);
        out.push_str(core::str::from_utf8(&s.digits[..j as usize]).unwrap());
        e2 -= j;
        if e2 >= 0 {
            for _ in 0..e2 + 1 {
                out.push('0');
            }
            e2 = -1;
        }
    }
    if flag_dp {
        out.push('.');
    }
    if e2 < -1 && precision > 0 {
        let nn = (-1 - e2).min(precision);
        for _ in 0..nn {
            out.push('0');
        }
        precision -= nn;
    }
    if precision > 0 {
        let nn = (sn - j).min(precision);
        if nn > 0 {
            out.push_str(core::str::from_utf8(&s.digits[j as usize..(j + nn) as usize]).unwrap());
            precision -= nn;
        }
        if precision > 0 && !flag_rtz {
            for _ in 0..precision {
                out.push('0');
            }
        }
    }
    if flag_rtz && flag_dp {
        while out.ends_with('0') {
            out.pop();
        }
        if out.ends_with('.') {
            if bang {
                out.push('0');
            } else {
                out.pop();
            }
        }
    }
    if etexp {
        let mut exp = s.idp - 1;
        out.push('e');
        if exp < 0 {
            out.push('-');
            exp = -exp;
        } else {
            out.push('+');
        }
        if exp >= 100 {
            out.push((b'0' + (exp / 100) as u8) as char);
            exp %= 100;
        }
        out.push((b'0' + (exp / 10) as u8) as char);
        out.push((b'0' + (exp % 10) as u8) as char);
    }
    out
}

/// `CAST(x AS TEXT)` for a REAL: `vdbeMemRenderNum` with the default
/// `db->nFpDigit = 17`, that is `"%!.17g"`.
pub fn real_to_text(t: &Tables, bits: u64) -> String {
    render_g(t, bits, 17, true)
}

fn is_space(c: u8) -> bool {
    c == b' ' || (0x09..=0x0d).contains(&c)
}

/// What `sqlite3AtoF` computed: the return code, the bits of `*pResult`, and
/// the `(s, d)` it passed to `sqlite3Fp10Convert2` (None for 0, Inf, no digits).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtoF {
    pub rc: i32,
    pub bits: u64,
    pub call: Option<(u64, i64)>,
}

/// `sqlite3AtoF(z, &r)` on a byte string (the C code stops at the first NUL).
pub fn atof(t: &Tables, input: &[u8]) -> AtoF {
    const LARGEST_UINT64: u64 = u64::MAX;
    let z: Vec<u8> = input.iter().copied().take_while(|&c| c != 0).chain(core::iter::once(0)).collect();
    let mut k = 0usize;
    let mut neg = false;
    let mut s: u64 = 0;
    let mut d: i64 = 0;
    let mut m_state: i32 = 0;
    let digit = |c: u8| -> Option<u64> { if c.is_ascii_digit() { Some((c - b'0') as u64) } else { None } };
    // start_of_text / parse_integer_part, as a loop over the gotos.
    let mut integer_start: Option<u64> = None;
    loop {
        if let Some(v) = digit(z[k]) {
            integer_start = Some(v);
            break;
        } else if z[k] == b'-' {
            neg = true;
            k += 1;
            if let Some(v) = digit(z[k]) {
                integer_start = Some(v);
            }
            break;
        } else if z[k] == b'+' {
            k += 1;
            if let Some(v) = digit(z[k]) {
                integer_start = Some(v);
            }
            break;
        } else if is_space(z[k]) {
            while is_space(z[k]) {
                k += 1;
            }
            continue;
        } else {
            s = 0;
            break;
        }
    }
    if let Some(v) = integer_start {
        m_state = 1;
        s = v;
        k += 1;
        while let Some(v) = digit(z[k]) {
            s = s * 10 + v;
            k += 1;
            if s >= (LARGEST_UINT64 - 9) / 10 {
                m_state = 9;
                while z[k].is_ascii_digit() {
                    k += 1;
                    d += 1;
                }
                break;
            }
        }
    }
    if z[k] == b'.' {
        k += 1;
        if z[k].is_ascii_digit() {
            m_state |= 1;
            loop {
                if s < (LARGEST_UINT64 - 9) / 10 {
                    s = s * 10 + (z[k] - b'0') as u64;
                    if mutation() != 8 {
                        d -= 1;
                    }
                } else {
                    m_state = 11;
                }
                k += 1;
                if !z[k].is_ascii_digit() {
                    break;
                }
            }
        } else if m_state == 0 {
            return AtoF { rc: 0, bits: 0, call: None };
        }
        m_state |= 2;
    } else if m_state == 0 {
        let rest: Vec<u8> = z[k..z.len() - 1].iter().map(|c| c.to_ascii_lowercase()).collect();
        if rest == b"inf" {
            return AtoF { rc: 0x13, bits: if neg { INF_BITS | 1 << 63 } else { INF_BITS }, call: None };
        }
        return AtoF { rc: 0, bits: 0, call: None };
    }
    if z[k] == b'e' || z[k] == b'E' {
        k += 1;
        let esign: i64;
        if z[k] == b'-' {
            esign = -1;
            k += 1;
        } else {
            esign = 1;
            if z[k] == b'+' {
                k += 1;
            }
        }
        if let Some(v) = digit(z[k]) {
            let mut exp: u64 = v;
            k += 1;
            m_state |= 2;
            while let Some(v) = digit(z[k]) {
                exp = exp.wrapping_mul(10).wrapping_add(v).wrapping_add(exp & (0xff_u64 << 32));
                k += 1;
            }
            d += esign * (exp & ((1u64 << 48) - 1)) as i64;
        } else {
            k -= 1;
        }
    }
    let (mut bits, call);
    if s == 0 {
        bits = 0;
        call = None;
        m_state |= 4;
    } else {
        bits = fp10_convert2(t, s, d);
        call = Some((s, d));
    }
    if neg {
        bits |= 1 << 63;
    }
    let rc = if z[k] == 0 {
        m_state
    } else if is_space(z[k]) {
        while is_space(z[k]) {
            k += 1;
        }
        if z[k] == 0 { m_state } else { (0xffff_fff0_u32 as i32) | m_state }
    } else {
        (0xffff_fff0_u32 as i32) | m_state
    };
    AtoF { rc, bits, call }
}

/// `CAST(CAST(x AS TEXT) AS REAL)`: the bits that come back.
pub fn round_trip(t: &Tables, bits: u64) -> u64 {
    atof(t, real_to_text(t, bits).as_bytes()).bits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_renderings_and_parses() {
        let t = tables();
        for (x, want) in [
            (47.49f64, "47.49"),
            (0.1, "0.1"),
            (1.0, "1.0"),
            (100.0, "100.0"),
            (1e20, "1.0e+20"),
            (1.5e-7, "1.5e-07"),
            (f64::MAX, "1.7976931348623157e+308"),
            (5e-324, "4.9406564584124654e-324"),
            (-2.5, "-2.5"),
            (0.0, "0.0"),
            (-0.0, "0.0"),
            (f64::INFINITY, "Inf"),
            (f64::NEG_INFINITY, "-Inf"),
            // What SQLite 3.55.0 prints (checked against the real build).
            (1.0 / 3.0, "0.33333333333333332"),
        ] {
            assert_eq!(real_to_text(&t, x.to_bits()), want, "{x:e}");
        }
        for (s, x) in [("47.49", 47.49f64), ("1e308", 1e308), ("-0.5", -0.5), (" 12 ", 12.0), ("4.9406564584124654e-324", 5e-324)] {
            let a = atof(&t, s.as_bytes());
            assert_eq!(a.bits, x.to_bits(), "{s}");
        }
        assert_eq!(atof(&t, b"inf").bits, INF_BITS);
        assert_eq!(atof(&t, b"1e400").bits, INF_BITS);
    }

    #[test]
    fn multiply160_matches_portable_schoolbook() {
        // The portable branch of sqlite3Multiply160, transcribed.
        fn portable(a: u64, a_lo: u32, b: u64) -> (u64, u32) {
            let x2 = a >> 32;
            let x1 = a & 0xffff_ffff;
            let x0 = a_lo as u64;
            let y1 = b >> 32;
            let y0 = b & 0xffff_ffff;
            let x2y1 = x2 * y1;
            let r4 = x2y1 >> 32;
            let x2y0 = x2 * y0;
            let x1y1 = x1 * y1;
            let mut r3 = (x2y1 & 0xffff_ffff) + (x2y0 >> 32) + (x1y1 >> 32);
            let x1y0 = x1 * y0;
            let x0y1 = x0 * y1;
            let mut r2 = (x2y0 & 0xffff_ffff) + (x1y1 & 0xffff_ffff) + (x1y0 >> 32) + (x0y1 >> 32);
            let x0y0 = x0 * y0;
            let r1 = (x1y0 & 0xffff_ffff) + (x0y1 & 0xffff_ffff) + (x0y0 >> 32);
            r2 += r1 >> 32;
            r3 += r2 >> 32;
            ((r4 << 32).wrapping_add(r3), (r2 & 0xffff_ffff) as u32)
        }
        let mut s = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        for _ in 0..200_000 {
            let (a, l, b) = (next(), next() as u32, next());
            assert_eq!(multiply160(a, l, b), portable(a, l, b));
        }
        for (a, l, b) in [(u64::MAX, u32::MAX, u64::MAX), (0, 0, 0), (1 << 63, 0, 1 << 63)] {
            assert_eq!(multiply160(a, l, b), portable(a, l, b));
        }
    }
}
