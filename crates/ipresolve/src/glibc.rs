//! glibc 2.39 model: `inet_aton`, `inet_addr`, `inet_pton`, the numeric part
//! of `getaddrinfo`, and the `gethostbyname` digits-and-dots shortcut.
//!
//! Each function is a line-by-line transliteration of the glibc source named
//! in its doc comment, and each is checked against the real glibc in
//! `tests/` (live differential and a recorded corpus).

use core::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::cstr::{at, c_str, hex_val, is_c_space, kernel_ifname, strtoul_base0, strtoull_base10};
use crate::{Addr, DigitsDots, Family, Gai, GaiError, Hints, Interfaces};

/// `IFNAMSIZ`: glibc's `if_nametoindex` returns 0 for names this long or longer.
const IFNAMSIZ: usize = 16;

/// `inet_aton_end` (resolv/inet_addr.c): the shared core of `inet_aton`,
/// `inet_addr` and `__inet_aton_exact`.
///
/// Returns the address and the index of the first byte that was not
/// converted. That byte is NUL (end of string) or a C-locale space; anything
/// after a space is never looked at.
///
/// Rules: one to four parts separated by `.`; each part is a C integer
/// constant (`0x` hex, leading `0` octal, else decimal); all parts but the
/// last are at most 255; the last fills the remaining bytes, so it may be up
/// to `0xffffffff`, `0xffffff`, `0xffff` or `0xff` for one to four parts.
pub fn inet_aton_end(s: &[u8]) -> Option<(Ipv4Addr, usize)> {
    const MAX: [u64; 4] = [0xffff_ffff, 0xff_ffff, 0xffff, 0xff];
    let s = c_str(s);
    let mut bytes = [0u8; 4];
    let mut n = 0usize; // parts stored so far (pp - res.bytes)
    let mut i = 0usize;
    let val: u64;
    loop {
        if !at(s, i).is_ascii_digit() {
            return None;
        }
        // strtoul: ULONG_MAX + ERANGE, or anything above 0xffffffff, fails.
        let (ul, end) = strtoul_base0(s, i);
        if ul > 0xffff_ffff {
            return None;
        }
        i = end;
        if at(s, i) == b'.' {
            if n > 2 || ul > 0xff {
                return None;
            }
            bytes[n] = ul as u8;
            n += 1;
            i += 1;
        } else {
            val = ul;
            break;
        }
    }
    let c = at(s, i);
    if c != 0 && !is_c_space(c) {
        return None;
    }
    if val > MAX[n] {
        return None;
    }
    let word = u32::from_be_bytes(bytes) | val as u32;
    Some((Ipv4Addr::from(word), i))
}

/// `inet_aton` (`__inet_aton_ignore_trailing`): stops at the first space and
/// ignores everything after it, so `"127.0.0.1 evil.example"` is 127.0.0.1.
pub fn inet_aton(s: &[u8]) -> Option<Ipv4Addr> {
    inet_aton_end(s).map(|(a, _)| a)
}

/// `inet_addr`: the same parse as [`inet_aton`]. glibc returns `INADDR_NONE`
/// (255.255.255.255) on failure, which callers cannot tell apart from a real
/// 255.255.255.255; this returns `None` instead.
pub fn inet_addr(s: &[u8]) -> Option<Ipv4Addr> {
    inet_aton(s)
}

/// `__inet_aton_exact`: [`inet_aton`] that must consume the whole string.
/// This is the IPv4 test inside `getaddrinfo` and `gethostbyname`.
pub fn inet_aton_exact(s: &[u8]) -> Option<Ipv4Addr> {
    match inet_aton_end(s) {
        Some((a, end)) if at(c_str(s), end) == 0 => Some(a),
        _ => None,
    }
}

/// `inet_pton4` (resolv/inet_pton.c) over `s[..]`: exactly four decimal
/// octets, each 0..=255 without leading zeros, nothing else.
pub fn inet_pton4(s: &[u8]) -> Option<Ipv4Addr> {
    pton4_range(c_str(s)).map(Ipv4Addr::from)
}

fn pton4_range(src: &[u8]) -> Option<[u8; 4]> {
    let mut tmp = [0u8; 4];
    let mut tp = 0usize;
    let mut saw_digit = false;
    let mut octets = 0;
    for &ch in src {
        if ch.is_ascii_digit() {
            let new = tmp[tp] as u32 * 10 + (ch - b'0') as u32;
            if saw_digit && tmp[tp] == 0 {
                return None;
            }
            if new > 255 {
                return None;
            }
            tmp[tp] = new as u8;
            if !saw_digit {
                octets += 1;
                if octets > 4 {
                    return None;
                }
                saw_digit = true;
            }
        } else if ch == b'.' && saw_digit {
            if octets == 4 {
                return None;
            }
            tp += 1;
            tmp[tp] = 0;
            saw_digit = false;
        } else {
            return None;
        }
    }
    if octets < 4 {
        return None;
    }
    Some(tmp)
}

/// `inet_pton(AF_INET6, s)` (resolv/inet_pton.c `inet_pton6`).
pub fn inet_pton6(s: &[u8]) -> Option<Ipv6Addr> {
    pton6_range(c_str(s)).map(Ipv6Addr::from)
}

fn pton6_range(s: &[u8]) -> Option<[u8; 16]> {
    let mut tmp = [0u8; 16];
    let endp = 16usize;
    let mut tp = 0usize;
    let mut colonp: Option<usize> = None;
    let mut src = 0usize;
    let end = s.len();
    if src == end {
        return None;
    }
    if s[src] == b':' {
        src += 1;
        if src == end || s[src] != b':' {
            return None;
        }
    }
    let mut curtok = src;
    let mut xdigits_seen = 0usize;
    let mut val: u32 = 0;
    while src < end {
        let ch = s[src];
        src += 1;
        if let Some(d) = hex_val(ch) {
            if xdigits_seen == 4 {
                return None;
            }
            val = (val << 4) | d as u32;
            if val > 0xffff {
                return None;
            }
            xdigits_seen += 1;
            continue;
        }
        if ch == b':' {
            curtok = src;
            if xdigits_seen == 0 {
                if colonp.is_some() {
                    return None;
                }
                colonp = Some(tp);
                continue;
            } else if src == end {
                return None;
            }
            if tp + 2 > endp {
                return None;
            }
            tmp[tp] = (val >> 8) as u8;
            tmp[tp + 1] = val as u8;
            tp += 2;
            xdigits_seen = 0;
            val = 0;
            continue;
        }
        if ch == b'.' && tp + 4 <= endp {
            if let Some(v4) = pton4_range(&s[curtok..end]) {
                tmp[tp..tp + 4].copy_from_slice(&v4);
                tp += 4;
                xdigits_seen = 0;
                break;
            }
        }
        return None;
    }
    if xdigits_seen > 0 {
        if tp + 2 > endp {
            return None;
        }
        tmp[tp] = (val >> 8) as u8;
        tmp[tp + 1] = val as u8;
        tp += 2;
    }
    if let Some(cp) = colonp {
        if tp == endp {
            return None;
        }
        let n = tp - cp;
        tmp.copy_within(cp..cp + n, endp - n);
        for b in &mut tmp[cp..endp - n] {
            *b = 0;
        }
        tp = endp;
    }
    if tp != endp {
        return None;
    }
    Some(tmp)
}

/// glibc `IN6_IS_ADDR_LINKLOCAL || IN6_IS_ADDR_MC_NODELOCAL ||
/// IN6_IS_ADDR_MC_LINKLOCAL`: the addresses whose scope may name an interface.
fn scope_may_be_interface(a: &[u8; 16]) -> bool {
    (a[0] == 0xfe && (a[1] & 0xc0) == 0x80) || (a[0] == 0xff && matches!(a[1] & 0x0f, 1 | 2))
}

/// `__inet6_scopeid_pton` (inet/inet6_scopeid_pton.c): the part after `%`.
///
/// For link-local unicast and node/link-local multicast an interface name is
/// tried first: names of 16 bytes or more are refused, the rest go to the
/// kernel, which cuts an alias suffix at `:` (`eth0:1` is `eth0`) before
/// asking `ifs`. Then a decimal number of at most `u32::MAX` with nothing
/// after it. Leading zeros are fine.
pub fn scopeid_pton(addr: &[u8; 16], scope: &[u8], ifs: &dyn Interfaces) -> Option<u32> {
    let scope = c_str(scope);
    if scope_may_be_interface(addr) && scope.len() < IFNAMSIZ {
        let n = ifs.if_nametoindex(kernel_ifname(scope));
        if n != 0 {
            return Some(n);
        }
    }
    if at(scope, 0).is_ascii_digit() {
        let (v, end) = strtoull_base10(scope, 0);
        if at(scope, end) == 0 && v <= u32::MAX as u64 {
            return Some(v as u32);
        }
    }
    None
}

fn is_v4mapped(a: &[u8; 16]) -> bool {
    a[..10].iter().all(|&b| b == 0) && a[10] == 0xff && a[11] == 0xff
}

/// `getaddrinfo(name, NULL, hints, ...)` (nss/getaddrinfo.c
/// `text_to_binary_address` then `try_simple_gethostbyname`), up to the point
/// where glibc would consult NSS (`/etc/hosts`, DNS, ...).
///
/// * `__inet_aton_exact` first, so every legacy IPv4 form is numeric:
///   `0177.0.0.1`, `0x7f.1`, `2130706433` and `127.1` are all 127.0.0.1.
/// * Then `inet_pton(AF_INET6)` on the text before the first `%`, and the
///   scope id after it.
/// * With `AF_INET`, an IPv4-mapped IPv6 literal is returned as plain IPv4:
///   `::ffff:127.0.0.1` dials 127.0.0.1.
/// * A name that is not numeric returns [`Gai::Lookup`], except that with
///   `AF_INET` (and no `AI_CANONNAME`) the digits-and-dots shortcut rejects
///   all-numeric names and IPv6-looking names without a lookup.
pub fn getaddrinfo(name: &[u8], hints: Hints, ifs: &dyn Interfaces) -> Gai {
    let name = c_str(name);
    if let Some(a) = inet_aton_exact(name) {
        return match hints.family {
            Family::Unspec | Family::Inet => Gai::Addr(Addr::v4(a)),
            Family::Inet6 if hints.v4mapped => Gai::Addr(Addr::v6(a.to_ipv6_mapped(), 0)),
            Family::Inet6 => Gai::Error(GaiError::AddrFamily),
        };
    }
    let (text, scope) = match name.iter().position(|&b| b == b'%') {
        Some(p) => (&name[..p], Some(&name[p + 1..])),
        None => (name, None),
    };
    if let Some(mut a) = pton6_range(text) {
        let mut v4 = None;
        match hints.family {
            Family::Unspec | Family::Inet6 => {}
            Family::Inet if is_v4mapped(&a) => {
                // at->addr[0] = at->addr[3]: the scope test below then looks
                // at these modified bytes, exactly as glibc does.
                let w = [a[12], a[13], a[14], a[15]];
                a[..4].copy_from_slice(&w);
                v4 = Some(Ipv4Addr::from(w));
            }
            Family::Inet => return Gai::Error(GaiError::AddrFamily),
        }
        let mut scope_id = 0;
        if let Some(scope) = scope {
            match scopeid_pton(&a, scope, ifs) {
                Some(id) => scope_id = id,
                None => return Gai::Error(GaiError::NoName),
            }
        }
        return match v4 {
            Some(v4) => Gai::Addr(Addr::v4(v4)),
            None => Gai::Addr(Addr::v6(Ipv6Addr::from(a), scope_id)),
        };
    }
    if hints.numeric_host {
        return Gai::Error(GaiError::NoName);
    }
    if hints.family == Family::Inet && !hints.canonname {
        // try_simple_gethostbyname -> gethostbyname2_r(AF_INET)
        return match digits_dots(name, Family::Inet) {
            DigitsDots::NotHandled => Gai::Lookup,
            DigitsDots::NotFound => Gai::Error(GaiError::NoName),
            DigitsDots::Found(ip) => Gai::Addr(Addr { ip, scope_id: 0 }),
        };
    }
    Gai::Lookup
}

/// `__nss_hostname_digits_dots` (nss/digits_dots.c): the shortcut
/// `gethostbyname`, `gethostbyname2` and `getaddrinfo(AF_INET)` take before
/// NSS. `Family::Unspec` behaves as `AF_INET` (glibc ignores `RES_USE_INET6`
/// since 2.26).
///
/// * A name that starts with a digit and holds only digits and dots, and does
///   not end in a dot, is answered here: `__inet_aton_exact` for `AF_INET`,
///   `inet_pton(AF_INET6)` for `AF_INET6`, else HOST_NOT_FOUND.
/// * A name that starts with a hex digit and contains `:`, or starts with
///   `:`, is HOST_NOT_FOUND for `AF_INET`; for `AF_INET6` it is answered with
///   `inet_pton(AF_INET6)` when it holds only hex digits, `:` and `.` and
///   does not end in a dot.
/// * Anything else goes on to NSS.
pub fn digits_dots(name: &[u8], family: Family) -> DigitsDots {
    let name = c_str(name);
    let n0 = at(name, 0);
    let inet6 = family == Family::Inet6;
    if !(n0.is_ascii_digit() || n0.is_ascii_hexdigit() || n0 == b':') {
        return DigitsDots::NotHandled;
    }
    if n0.is_ascii_digit() && name.iter().all(|&c| c.is_ascii_digit() || c == b'.') && name.last() != Some(&b'.') {
        let found = if inet6 { inet_pton6(name).map(IpAddr::V6) } else { inet_aton_exact(name).map(IpAddr::V4) };
        return match found {
            Some(ip) => DigitsDots::Found(ip),
            None => DigitsDots::NotFound,
        };
    }
    if (n0.is_ascii_hexdigit() && name.contains(&b':')) || n0 == b':' {
        if !inet6 {
            return DigitsDots::NotFound;
        }
        if name.iter().all(|&c| c.is_ascii_hexdigit() || c == b':' || c == b'.') && name.last() != Some(&b'.') {
            return match inet_pton6(name) {
                Some(a) => DigitsDots::Found(IpAddr::V6(a)),
                None => DigitsDots::NotFound,
            };
        }
    }
    DigitsDots::NotHandled
}

/// `gethostbyname(name)` up to NSS: the digits-and-dots shortcut for
/// `AF_INET`. `Gai::Error(NoName)` stands for `HOST_NOT_FOUND`.
pub fn gethostbyname(name: &[u8]) -> Gai {
    match digits_dots(name, Family::Inet) {
        DigitsDots::NotHandled => Gai::Lookup,
        DigitsDots::NotFound => Gai::Error(GaiError::NoName),
        DigitsDots::Found(ip) => Gai::Addr(Addr { ip, scope_id: 0 }),
    }
}
