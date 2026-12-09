//! Zero-dependency IP address parsing and **[RFC 5952](https://www.rfc-editor.org/rfc/rfc5952)**
//! canonical text generation for IPv6, plus strict IPv4.
//!
//! The textual form of an IPv6 address is highly ambiguous: `2001:0DB8::1`,
//! `2001:db8:0:0:0:0:0:1` and `2001:db8::1` are the same address. RFC 5952
//! fixes exactly one *canonical* text for each address — lowercase hex, no
//! leading zeros, the longest run of zero groups (leftmost on a tie) replaced
//! by `::`, and the IPv4-mapped block `::ffff:0:0/96` written with a dotted
//! quad. Anything that de-duplicates, logs, or allow-lists addresses as text
//! needs that one form, or two spellings of one address slip past as two.
//!
//! [`canonical`] turns any accepted spelling into the RFC 5952 form;
//! [`is_canonical`] reports whether a string already is it. Parsing is strict
//! (it matches CPython's `ipaddress`): no zone ids, no leading zeros in IPv4
//! octets, at most one `::`, exactly the right number of groups.
//!
//! The crate is `#![no_std]` (only `alloc` is required), forbids
//! non-memory-safe code, and has zero external dependencies.
//!
//! # Example
//! ```
//! use ipcanon::{canonical, is_canonical};
//! assert_eq!(canonical("2001:0DB8::0001").unwrap(), "2001:db8::1");
//! assert_eq!(canonical("::ffff:192.168.0.1").unwrap(), "::ffff:192.168.0.1");
//! assert_eq!(canonical("1:0:0:4:0:0:0:8").unwrap(), "1:0:0:4::8");
//! assert!(!is_canonical("2001:DB8::1"));
//! assert!(is_canonical("2001:db8::1"));
//! ```
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use core::fmt::Write as _;

/// A parsed IP address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IpAddr {
    /// An IPv4 address (4 octets).
    V4([u8; 4]),
    /// An IPv6 address (16 octets).
    V6([u8; 16]),
}

/// Parse an IPv4 *or* IPv6 address (auto-detected), strictly.
pub fn parse(s: &str) -> Option<IpAddr> {
    if let Some(v4) = parse_v4(s) {
        return Some(IpAddr::V4(v4));
    }
    parse_v6(s).map(IpAddr::V6)
}

/// Parse a strict dotted-quad IPv4 address: four decimal octets `0..=255` with
/// no leading zeros.
pub fn parse_v4(s: &str) -> Option<[u8; 4]> {
    let mut out = [0u8; 4];
    let mut parts = s.split('.');
    for slot in out.iter_mut() {
        *slot = parse_octet(parts.next()?)?;
    }
    if parts.next().is_some() {
        return None;
    }
    Some(out)
}

fn parse_octet(t: &str) -> Option<u8> {
    let b = t.as_bytes();
    if b.is_empty() || b.len() > 3 {
        return None;
    }
    if b.len() > 1 && b[0] == b'0' {
        return None; // no leading zeros
    }
    let mut v: u32 = 0;
    for &c in b {
        if !c.is_ascii_digit() {
            return None;
        }
        v = v * 10 + (c - b'0') as u32;
    }
    if v > 255 {
        return None;
    }
    Some(v as u8)
}

/// Parse an IPv6 address (RFC 4291 textual forms, including an embedded IPv4 in
/// the low 32 bits). Strict: no zone id, at most one `::`, no empty groups.
pub fn parse_v6(s: &str) -> Option<[u8; 16]> {
    if s.is_empty() || s.contains('%') {
        return None;
    }
    // Split on the single allowed "::".
    let mut halves = s.split("::");
    let head = halves.next()?;
    let tail = halves.next();
    if halves.next().is_some() {
        return None; // more than one "::"
    }

    let mut groups = [0u16; 8];
    match tail {
        None => {
            // No "::": exactly 8 groups, last may be IPv4.
            let n = fill_groups(head, &mut groups, 0, true)?;
            if n != 8 {
                return None;
            }
        }
        Some(tail) => {
            // "::" present: head groups, then zero fill, then tail groups.
            let mut headbuf = [0u16; 8];
            let hn = fill_groups(head, &mut headbuf, 0, false)?;
            let mut tailbuf = [0u16; 8];
            let tn = fill_groups(tail, &mut tailbuf, 0, true)?;
            // "::" must stand for at least one zero group.
            if hn + tn >= 8 {
                return None;
            }
            groups[..hn].copy_from_slice(&headbuf[..hn]);
            for i in 0..tn {
                groups[8 - tn + i] = tailbuf[i];
            }
        }
    }

    let mut out = [0u8; 16];
    for (i, g) in groups.iter().enumerate() {
        out[2 * i] = (g >> 8) as u8;
        out[2 * i + 1] = (g & 0xff) as u8;
    }
    Some(out)
}

/// Parse a `:`-separated group list into `groups[start..]`, returning the count
/// of u16 groups written. Only the final token may be an embedded IPv4 (when
/// `v4_last` is set), which expands to two groups. An empty token fails.
fn fill_groups(part: &str, groups: &mut [u16; 8], start: usize, v4_last: bool) -> Option<usize> {
    if part.is_empty() {
        return Some(0);
    }
    let tokens: alloc::vec::Vec<&str> = part.split(':').collect();
    let mut idx = start;
    for (i, tok) in tokens.iter().enumerate() {
        let is_last = i == tokens.len() - 1;
        if is_last && v4_last && tok.contains('.') {
            let v4 = parse_v4(tok)?;
            if idx + 2 > 8 {
                return None;
            }
            groups[idx] = ((v4[0] as u16) << 8) | v4[1] as u16;
            groups[idx + 1] = ((v4[2] as u16) << 8) | v4[3] as u16;
            idx += 2;
        } else {
            let g = parse_hextet(tok)?;
            if idx >= 8 {
                return None;
            }
            groups[idx] = g;
            idx += 1;
        }
    }
    Some(idx - start)
}

fn parse_hextet(t: &str) -> Option<u16> {
    let b = t.as_bytes();
    if b.is_empty() || b.len() > 4 {
        return None;
    }
    let mut v: u16 = 0;
    for &c in b {
        let d = match c {
            b'0'..=b'9' => (c - b'0') as u16,
            b'a'..=b'f' => (c - b'a' + 10) as u16,
            b'A'..=b'F' => (c - b'A' + 10) as u16,
            _ => return None,
        };
        v = (v << 4) | d;
    }
    Some(v)
}

/// The RFC 5952 canonical text of an IPv4 address (plain dotted decimal).
pub fn canonical_v4(b: &[u8; 4]) -> String {
    let mut s = String::new();
    let _ = write!(s, "{}.{}.{}.{}", b[0], b[1], b[2], b[3]);
    s
}

/// The RFC 5952 canonical text of an IPv6 address.
pub fn canonical_v6(b: &[u8; 16]) -> String {
    let mut g = [0u16; 8];
    for i in 0..8 {
        g[i] = ((b[2 * i] as u16) << 8) | b[2 * i + 1] as u16;
    }

    // IPv4-mapped block ::ffff:0:0/96 -> dotted quad for the low 32 bits.
    if g[0] == 0 && g[1] == 0 && g[2] == 0 && g[3] == 0 && g[4] == 0 && g[5] == 0xffff {
        let mut s = String::from("::ffff:");
        let _ = write!(s, "{}.{}.{}.{}", b[12], b[13], b[14], b[15]);
        return s;
    }

    // Longest run of zero groups (length >= 2), leftmost on a tie.
    let (mut best_start, mut best_len) = (usize::MAX, 0usize);
    let mut i = 0;
    while i < 8 {
        if g[i] == 0 {
            let j = (i..8).take_while(|&k| g[k] == 0).count();
            if j > best_len {
                best_len = j;
                best_start = i;
            }
            i += j;
        } else {
            i += 1;
        }
    }
    if best_len < 2 {
        best_start = usize::MAX;
    }

    let mut s = String::new();
    let mut i = 0;
    while i < 8 {
        if i == best_start {
            s.push_str("::");
            i += best_len;
            continue;
        }
        if !s.is_empty() && !s.ends_with(':') {
            s.push(':');
        }
        let _ = write!(s, "{:x}", g[i]);
        i += 1;
    }
    s
}

/// Canonicalize any accepted IPv4/IPv6 spelling to its RFC 5952 form.
///
/// An IPv6 scoped-address zone id (`fe80::1%eth0`, RFC 4007) is accepted: the
/// address is canonicalized and the `%zone` suffix is preserved verbatim. The
/// zone must be non-empty and contain no further `%`, and only IPv6 addresses
/// may carry one — matching CPython `ipaddress` and Go `net/netip`.
pub fn canonical(s: &str) -> Option<String> {
    if let Some(pct) = s.find('%') {
        let (addr, rest) = s.split_at(pct);
        let zone = &rest[1..];
        if zone.is_empty() || zone.contains('%') {
            return None;
        }
        let b = parse_v6(addr)?;
        let mut out = canonical_v6(&b);
        out.push('%');
        out.push_str(zone);
        return Some(out);
    }
    match parse(s)? {
        IpAddr::V4(b) => Some(canonical_v4(&b)),
        IpAddr::V6(b) => Some(canonical_v6(&b)),
    }
}

/// `true` iff `s` is already in canonical form (parses and equals [`canonical`]).
pub fn is_canonical(s: &str) -> bool {
    canonical(s).as_deref() == Some(s)
}
