//! musl 1.2 model (Alpine and other musl-based containers): `inet_aton`,
//! `inet_pton` and the numeric part of `getaddrinfo`
//! (`__lookup_name` / `__lookup_ipliteral`), for 64-bit and 32-bit targets
//! ([`Word`]).
//!
//! Checked against the musl `libc.a` that ships with Rust's
//! `x86_64-unknown-linux-musl` and `i686-unknown-linux-musl` targets (see
//! `tests/`).
//!
//! Differences from glibc that matter for filters:
//! * no trailing-space tolerance: `"127.0.0.1 x"` is not an address;
//! * `getaddrinfo` refuses empty names and names of 255 bytes or more before
//!   anything else, even numeric ones;
//! * `AF_INET` does not unwrap `::ffff:a.b.c.d` (glibc does);
//! * a wrong family is `EAI_NODATA` (glibc: `EAI_ADDRFAMILY`);
//! * a scope id may name an interface only for link-local unicast and
//!   link-local multicast (glibc also allows node-local multicast), and a
//!   numeric scope that has junk after the digits is tried as a name, and a
//!   long name is cut to 15 bytes instead of refused (`fe80::1%lo:` followed
//!   by 20 bytes is interface `lo` on musl, an error on glibc);
//! * on 32-bit targets an out-of-range single number is 255.255.255.255.

use core::net::{Ipv4Addr, Ipv6Addr};

use crate::cstr::{at, c_str, hex_val, kernel_ifname, strtoul_base0, strtoull_base10};
use crate::{Addr, Family, Gai, GaiError, Hints, Interfaces};

/// Width of C `unsigned long`, which decides what `strtoul` returns on
/// overflow.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Word {
    /// 64-bit targets (x86_64, aarch64): overflow gives `2^64 - 1`, which is
    /// out of range, so the string is rejected.
    Lp64,
    /// 32-bit targets (i386, armv7): overflow gives `0xffffffff`, and musl
    /// never checks `errno`, so a single out-of-range number such as
    /// `4294967296` or `99999999999` reads as 255.255.255.255.
    Ilp32,
}

/// `__inet_aton` (src/network/inet_aton.c) on a 64-bit target: one to four
/// parts, each a C integer constant, the last part filling the remaining
/// bytes. Nothing may follow the last part.
pub fn inet_aton(s: &[u8]) -> Option<Ipv4Addr> {
    inet_aton_word(s, Word::Lp64)
}

/// `__inet_aton` for a target whose `unsigned long` is `word`.
pub fn inet_aton_word(s: &[u8], word: Word) -> Option<Ipv4Addr> {
    let s = c_str(s);
    let mut a = [0u64; 4];
    let mut i = 0usize;
    let mut pos = 0usize;
    while i < 4 {
        // strtoul skips spaces and a sign, but isdigit(*s) rejects those.
        if !at(s, pos).is_ascii_digit() {
            return None;
        }
        let (v, z) = strtoul_base0(s, pos);
        a[i] = match word {
            Word::Lp64 => v,
            Word::Ilp32 => v.min(0xffff_ffff),
        };
        let c = at(s, z);
        if c != 0 && c != b'.' {
            return None;
        }
        if c == 0 {
            break;
        }
        pos = z + 1;
        i += 1;
    }
    if i == 4 {
        return None;
    }
    // switch (i) with fallthrough: spread the last part over the bytes left.
    if i == 0 {
        a[1] = a[0] & 0xff_ffff;
        a[0] >>= 24;
    }
    if i <= 1 {
        a[2] = a[1] & 0xffff;
        a[1] >>= 16;
    }
    if i <= 2 {
        a[3] = a[2] & 0xff;
        a[2] >>= 8;
    }
    let mut d = [0u8; 4];
    for k in 0..4 {
        if a[k] > 255 {
            return None;
        }
        d[k] = a[k] as u8;
    }
    Some(Ipv4Addr::from(d))
}

/// `inet_pton(AF_INET, s)`: four decimal octets of one to three digits, no
/// leading zero on a multi-digit octet, at most 255.
pub fn inet_pton4(s: &[u8]) -> Option<Ipv4Addr> {
    pton4_at(c_str(s), 0).map(Ipv4Addr::from)
}

fn pton4_at(s: &[u8], mut p: usize) -> Option<[u8; 4]> {
    let mut a = [0u8; 4];
    for (i, octet) in a.iter_mut().enumerate() {
        let mut v = 0u32;
        let mut j = 0;
        while j < 3 && at(s, p + j).is_ascii_digit() {
            v = 10 * v + (at(s, p + j) - b'0') as u32;
            j += 1;
        }
        if j == 0 || (j > 1 && at(s, p) == b'0') || v > 255 {
            return None;
        }
        *octet = v as u8;
        if at(s, p + j) == 0 && i == 3 {
            return Some(a);
        }
        if at(s, p + j) != b'.' {
            return None;
        }
        p += j + 1;
    }
    None
}

/// `inet_pton(AF_INET6, s)` (src/network/inet_pton.c).
pub fn inet_pton6(s: &[u8]) -> Option<Ipv6Addr> {
    pton6(c_str(s)).map(Ipv6Addr::from)
}

fn pton6(s: &[u8]) -> Option<[u8; 16]> {
    let mut ip = [0u16; 8];
    let mut brk: Option<usize> = None;
    let mut need_v4 = false;
    let mut p = 0usize;
    if at(s, p) == b':' {
        p += 1;
        if at(s, p) != b':' {
            return None;
        }
    }
    let mut i = 0usize;
    loop {
        if at(s, p) == b':' && brk.is_none() {
            brk = Some(i);
            ip[i & 7] = 0;
            p += 1;
            if at(s, p) == 0 {
                break;
            }
            if i == 7 {
                return None;
            }
            i += 1;
            continue;
        }
        let mut v = 0u32;
        let mut j = 0;
        while j < 4 {
            match hex_val(at(s, p + j)) {
                Some(d) => v = 16 * v + d as u32,
                None => break,
            }
            j += 1;
        }
        if j == 0 {
            return None;
        }
        ip[i & 7] = v as u16;
        if at(s, p + j) == 0 && (brk.is_some() || i == 7) {
            break;
        }
        if i == 7 {
            return None;
        }
        if at(s, p + j) != b':' {
            if at(s, p + j) != b'.' || (i < 6 && brk.is_none()) {
                return None;
            }
            need_v4 = true;
            i += 1;
            ip[i & 7] = 0;
            break;
        }
        p += j + 1;
        i += 1;
    }
    if let Some(brk) = brk {
        // memmove(ip+brk+7-i, ip+brk, 2*(i+1-brk)); zero the gap.
        let n = i + 1 - brk;
        ip.copy_within(brk..brk + n, brk + 7 - i);
        for g in &mut ip[brk..brk + 7 - i] {
            *g = 0;
        }
    }
    let mut a = [0u8; 16];
    for (k, g) in ip.iter().enumerate() {
        a[2 * k] = (g >> 8) as u8;
        a[2 * k + 1] = *g as u8;
    }
    if need_v4 {
        let v4 = pton4_at(s, p)?;
        a[12..].copy_from_slice(&v4);
    }
    Some(a)
}

/// Outcome of `__lookup_ipliteral`.
enum Literal {
    Addr(Addr),
    Error(GaiError),
    Unparsed,
}

fn lookup_ipliteral(name: &[u8], family: Family, ifs: &dyn Interfaces, word: Word) -> Literal {
    if let Some(a4) = inet_aton_word(name, word) {
        if family == Family::Inet6 {
            return Literal::Error(GaiError::NoData);
        }
        return Literal::Addr(Addr::v4(a4));
    }
    let pct = name.iter().position(|&b| b == b'%');
    let text = match pct {
        Some(p) if p < 64 => &name[..p],
        _ => name,
    };
    let a6 = match pton6(text) {
        Some(a) => a,
        None => return Literal::Unparsed,
    };
    if family == Family::Inet {
        return Literal::Error(GaiError::NoData);
    }
    let mut scope_id: u64 = 0;
    if let Some(p) = pct {
        let scope = &name[p + 1..];
        let mut is_name = true;
        if at(scope, 0).is_ascii_digit() {
            let (v, z) = strtoull_base10(scope, 0);
            scope_id = v;
            is_name = at(scope, z) != 0;
        }
        if is_name {
            let link_local = a6[0] == 0xfe && (a6[1] & 0xc0) == 0x80;
            let mc_link_local = a6[0] == 0xff && (a6[1] & 0x0f) == 0x02;
            if !link_local && !mc_link_local {
                return Literal::Error(GaiError::NoName);
            }
            // strncpy into ifr_name: the kernel reads 15 bytes and cuts at ':'.
            scope_id = ifs.if_nametoindex(kernel_ifname(scope)) as u64;
            if scope_id == 0 {
                return Literal::Error(GaiError::NoName);
            }
        }
        if scope_id > u32::MAX as u64 {
            return Literal::Error(GaiError::NoName);
        }
    }
    Literal::Addr(Addr::v6(Ipv6Addr::from(a6), scope_id as u32))
}

/// `getaddrinfo(name, NULL, hints, ...)` (src/network/getaddrinfo.c and
/// lookup_name.c) on a 64-bit target, up to the point where musl reads
/// `/etc/hosts` or asks DNS.
pub fn getaddrinfo(name: &[u8], hints: Hints, ifs: &dyn Interfaces) -> Gai {
    getaddrinfo_word(name, hints, ifs, Word::Lp64)
}

/// [`getaddrinfo`] for a target whose `unsigned long` is `word`.
pub fn getaddrinfo_word(name: &[u8], hints: Hints, ifs: &dyn Interfaces, word: Word) -> Gai {
    let name = c_str(name);
    // strnlen(name, 255) - 1 >= 254
    if name.is_empty() || name.len() >= 255 {
        return Gai::Error(GaiError::NoName);
    }
    let mut family = hints.family;
    let mut v4mapped = hints.v4mapped;
    if v4mapped {
        if family == Family::Inet6 {
            family = Family::Unspec;
        } else {
            v4mapped = false;
        }
    }
    match lookup_ipliteral(name, family, ifs, word) {
        Literal::Addr(a) => match a.ip {
            core::net::IpAddr::V4(v4) if v4mapped => Gai::Addr(Addr::v6(v4.to_ipv6_mapped(), 0)),
            _ => Gai::Addr(a),
        },
        Literal::Error(e) => Gai::Error(e),
        Literal::Unparsed if hints.numeric_host => Gai::Error(GaiError::NoName),
        Literal::Unparsed => Gai::Lookup,
    }
}
