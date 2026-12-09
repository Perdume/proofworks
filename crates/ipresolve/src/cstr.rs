//! Byte helpers shared by the libc models.
//!
//! Every model takes `&[u8]` and reads it the way C reads a `const char *`:
//! the string ends at the first NUL byte, and reading past the end yields NUL.
//! Character classes are the C locale ones (the locale every libc uses for
//! these functions, and the one a process starts in).

/// The part of `s` a C function sees: everything before the first NUL.
#[inline]
pub(crate) fn c_str(s: &[u8]) -> &[u8] {
    match s.iter().position(|&b| b == 0) {
        Some(n) => &s[..n],
        None => s,
    }
}

/// `s[i]`, or NUL past the end (C string semantics).
#[inline]
pub(crate) fn at(s: &[u8], i: usize) -> u8 {
    match s.get(i) {
        Some(&b) => b,
        None => 0,
    }
}

/// C-locale `isspace`: space, \t, \n, \v, \f, \r.
#[inline]
pub(crate) fn is_c_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// Value of a hex digit, or `None`.
#[inline]
pub(crate) fn hex_val(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

/// Value of `c` as a digit in `base` (8, 10 or 16), or `None`.
#[inline]
pub(crate) fn digit_in(c: u8, base: u32) -> Option<u32> {
    let d = hex_val(c)? as u32;
    if d < base { Some(d) } else { None }
}

/// `strtoul(s + i, &end, 0)` for a subject that starts with an ASCII digit,
/// as both glibc and musl implement it: `0x`/`0X` followed by a hex digit
/// selects base 16, another leading `0` selects base 8, anything else base 10.
/// A `0x` not followed by a hex digit converts just the `0` and stops at the
/// `x`.
///
/// Returns the value and the index of the first unconverted byte. The value
/// saturates at `u64::MAX`, which is what an LP64 `strtoul` returns (with
/// `ERANGE`) on overflow. Callers decide what overflow means, because glibc
/// and musl disagree.
pub(crate) fn strtoul_base0(s: &[u8], i: usize) -> (u64, usize) {
    debug_assert!(at(s, i).is_ascii_digit());
    let (base, mut j) = if at(s, i) == b'0' && (at(s, i + 1) | 0x20) == b'x' && hex_val(at(s, i + 2)).is_some() {
        (16u32, i + 2)
    } else if at(s, i) == b'0' {
        (8, i)
    } else {
        (10, i)
    };
    let mut v: u64 = 0;
    while let Some(d) = digit_in(at(s, j), base) {
        v = v.checked_mul(base as u64).and_then(|v| v.checked_add(d as u64)).unwrap_or(u64::MAX);
        j += 1;
    }
    (v, j)
}

/// `strtoull(s + i, &end, 10)` for a subject starting with an ASCII digit.
/// Saturates at `u64::MAX` on overflow.
pub(crate) fn strtoull_base10(s: &[u8], i: usize) -> (u64, usize) {
    let mut v: u64 = 0;
    let mut j = i;
    while at(s, j).is_ascii_digit() {
        let d = (at(s, j) - b'0') as u64;
        v = v.checked_mul(10).and_then(|v| v.checked_add(d)).unwrap_or(u64::MAX);
        j += 1;
    }
    (v, j)
}

/// The interface name Linux looks up for `SIOCGIFINDEX`: the kernel keeps at
/// most `IFNAMSIZ - 1` (15) bytes and cuts an alias suffix at the first `:`
/// (`eth0:1` is `eth0`). Both libcs' `if_nametoindex` end up here.
pub(crate) fn kernel_ifname(name: &[u8]) -> &[u8] {
    let name = &name[..name.len().min(15)];
    match name.iter().position(|&b| b == b':') {
        Some(p) => &name[..p],
        None => name,
    }
}
