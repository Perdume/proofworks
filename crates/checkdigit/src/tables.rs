//! Fixed tables: Verhoeff's dihedral group D5, Damm's quasigroup, the
//! research code `q10-l3`, and the two small fields behind `cd32` / `cd36`.

/// Multiplication table of the dihedral group D5 (Verhoeff 1969): `D5[a][b] = a * b`.
pub const D5: [[u8; 10]; 10] = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
    [1, 2, 3, 4, 0, 6, 7, 8, 9, 5],
    [2, 3, 4, 0, 1, 7, 8, 9, 5, 6],
    [3, 4, 0, 1, 2, 8, 9, 5, 6, 7],
    [4, 0, 1, 2, 3, 9, 5, 6, 7, 8],
    [5, 9, 8, 7, 6, 0, 4, 3, 2, 1],
    [6, 5, 9, 8, 7, 1, 0, 4, 3, 2],
    [7, 6, 5, 9, 8, 2, 1, 0, 4, 3],
    [8, 7, 6, 5, 9, 3, 2, 1, 0, 4],
    [9, 8, 7, 6, 5, 4, 3, 2, 1, 0],
];

/// Verhoeff's position permutations: `VP[k % 8][d]` is `p^k(d)` for
/// `p = (1 5 8 9 4 2 7 0)(3 6)`, `k` counted from the right (check digit = 0).
pub const VP: [[u8; 10]; 8] = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
    [1, 5, 7, 6, 2, 8, 3, 0, 9, 4],
    [5, 8, 0, 3, 7, 9, 6, 1, 4, 2],
    [8, 9, 1, 6, 0, 4, 3, 5, 2, 7],
    [9, 4, 5, 3, 1, 2, 6, 8, 7, 0],
    [4, 2, 8, 6, 5, 7, 3, 9, 0, 1],
    [2, 7, 9, 3, 8, 0, 6, 4, 1, 5],
    [7, 0, 4, 6, 9, 1, 3, 2, 5, 8],
];

/// Damm's totally anti-symmetric quasigroup of order 10 (Damm 2004, the table
/// every implementation uses): `interim = DAMM[interim][digit]`.
pub const DAMM: [[u8; 10]; 10] = [
    [0, 3, 1, 7, 5, 9, 8, 6, 4, 2],
    [7, 0, 9, 2, 1, 5, 4, 8, 6, 3],
    [4, 2, 0, 6, 8, 7, 1, 3, 5, 9],
    [1, 7, 5, 0, 9, 8, 3, 4, 2, 6],
    [6, 1, 2, 3, 0, 4, 5, 9, 7, 8],
    [3, 6, 7, 4, 2, 0, 9, 5, 8, 1],
    [5, 8, 6, 9, 7, 2, 0, 1, 3, 4],
    [8, 9, 4, 5, 3, 6, 2, 0, 1, 7],
    [9, 4, 3, 8, 6, 1, 7, 2, 0, 5],
    [2, 5, 8, 1, 4, 3, 6, 7, 9, 0],
];

/// `q10-l3`: a 3-digit decimal code (2 data digits + 1 check digit) that detects
/// every single error, adjacent transposition, twin, jump transposition and
/// jump twin error (Verhoeff 1969 showed such codes exist; this table was found
/// by SAT, `research/checkdigit/codes/q10_L3_all.txt`). `Q10L3[a][b]` is the
/// check digit of `ab`.
pub const Q10L3: [[u8; 10]; 10] = include!("q10l3.in");

/// `q10-l4`: a 4-digit decimal code (3 data digits + 1 check digit) that
/// detects every single error, adjacent transposition and twin error, the code
/// Verhoeff (1969, section 1.5) asked for and did not know to exist. Found by
/// SAT under the symbol symmetry `x -> x + 1 (mod 9)`, `9` fixed
/// (`research/checkdigit/codes/q10_L4_TW_z9.txt`); `Q10L4[a][b][c]` is the
/// check digit of `abc`. Invariant: `Q10L4[a+1][b+1][c+1] = Q10L4[a][b][c] + 1`
/// with `+ 1` taken mod 9 on `0..=8` and `9 + 1 = 9`.
pub const Q10L4: [[[u8; 10]; 10]; 10] = include!("q10l4.in");

/// GF(32) = GF(2)[x] / (x^5 + x^2 + 1): multiply by the primitive element x.
#[inline]
pub const fn gf32_mul_x(v: u8) -> u8 {
    let s = v << 1;
    if s & 0x20 != 0 { (s ^ 0x25) & 0x1f } else { s }
}

/// GF(4) = {0, 1, w, w+1} as 2-bit vectors (bit 1 = w), w^2 = w + 1:
/// multiply by w.
#[inline]
pub const fn gf4_mul_w(a: u8) -> u8 {
    // (a0 + a1 w) w = a1 + (a0 + a1) w
    let a0 = a & 1;
    let a1 = (a >> 1) & 1;
    a1 | ((a0 ^ a1) << 1)
}

/// GF(9) = GF(3)[i] / (i^2 + 1) as `b0 + 3 b1` for `b0 + b1 i`: multiply by the
/// primitive element 1 + i (order 8).
#[inline]
pub const fn gf9_mul_beta(b: u8) -> u8 {
    // (b0 + b1 i)(1 + i) = (b0 - b1) + (b0 + b1) i
    let b0 = b % 3;
    let b1 = b / 3;
    let r0 = (b0 + 3 - b1) % 3;
    let r1 = (b0 + b1) % 3;
    r0 + 3 * r1
}

/// GF(9) addition on the `b0 + 3 b1` encoding.
#[inline]
pub const fn gf9_add(a: u8, b: u8) -> u8 {
    (a % 3 + b % 3) % 3 + 3 * ((a / 3 + b / 3) % 3)
}

/// GF(9) negation on the `b0 + 3 b1` encoding.
#[inline]
pub const fn gf9_neg(a: u8) -> u8 {
    (3 - a % 3) % 3 + 3 * ((3 - a / 3) % 3)
}
