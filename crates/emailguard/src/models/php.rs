//! PHP's `filter_var($s, FILTER_VALIDATE_EMAIL)` (PHP 8.3, PCRE2 10.42), with
//! and without `FILTER_FLAG_EMAIL_UNICODE`.
//!
//! The filter is one PCRE regular expression (ext/filter/logical_filters.c,
//! after Michael Rushton's) with flags `iD`, plus `u` for the Unicode flag, and
//! a 320-byte limit. This module decides membership in that regular language
//! directly. The two leading look-aheads count "units" (an optional quote, an
//! escaped ASCII character or any other non-quote, non-backslash character,
//! and an optional quote) over every way of splitting the input, which a
//! longest-chain pass computes exactly. Without `u` the subject is bytes; with
//! `u` it is code points, and caseless `[a-z]` also matches U+212A and U+017F.
use crate::tables::{PCRE_L, PCRE_N, contains};
use alloc::vec::Vec;

const QUOTE: u32 = 0x22;
const BSL: u32 = 0x5C;

struct Mode {
    unicode: bool,
}

impl Mode {
    fn letter_or_number(&self, c: u32) -> bool {
        self.unicode && (contains(PCRE_L, c) || contains(PCRE_N, c))
    }
    /// `[a-z]` with `i`.
    fn alpha(&self, c: u32) -> bool {
        (c < 0x80 && (c as u8).is_ascii_alphabetic()) || (self.unicode && (c == 0x212A || c == 0x17F))
    }
    fn alnum(&self, c: u32) -> bool {
        self.alpha(c) || (0x30..=0x39).contains(&c)
    }
    /// `[\x21\x23-\x27\x2A\x2B\x2D\x2F-\x39\x3D\x3F\x5E-\x7E]` (+ `\pL\pN`) with `i`.
    fn atom(&self, c: u32) -> bool {
        matches!(c, 0x21 | 0x23..=0x27 | 0x2A | 0x2B | 0x2D | 0x2F..=0x39 | 0x3D | 0x3F | 0x5E..=0x7E)
            || self.alpha(c)
            || self.letter_or_number(c)
    }
    /// `[\x01-\x08\x0B\x0C\x0E-\x1F\x21\x23-\x5B\x5D-\x7F]` (+ `\pL\pN`) with `i`.
    fn qtext(&self, c: u32) -> bool {
        matches!(c, 0x01..=0x08 | 0x0B | 0x0C | 0x0E..=0x1F | 0x21 | 0x23..=0x5B | 0x5D..=0x7F)
            || self.alpha(c)
            || self.letter_or_number(c)
    }
}

/// The two negative look-aheads: no chain of 255 units from the start, and no
/// chain of 65 units that ends right before an `@`.
fn too_long(u: &[u32]) -> bool {
    let n = u.len();
    let mut best = alloc::vec![-1i32; n + 1];
    best[0] = 0;
    for p in 0..n {
        let c = best[p];
        if c < 0 {
            continue;
        }
        let mut starts = alloc::vec![p];
        if u[p] == QUOTE {
            starts.push(p + 1);
        }
        for q0 in starts {
            if q0 >= n {
                continue;
            }
            let e = if u[q0] == BSL {
                if q0 + 1 < n && u[q0 + 1] <= 0x7E { q0 + 2 } else { continue }
            } else if u[q0] != QUOTE {
                q0 + 1
            } else {
                continue;
            };
            best[e] = best[e].max(c + 1);
            if e < n && u[e] == QUOTE {
                best[e + 1] = best[e + 1].max(c + 1);
            }
        }
    }
    best.iter().any(|&b| b >= 255) || (0..n).any(|p| u[p] == u32::from(b'@') && best[p] >= 65)
}

fn hex(c: u32) -> bool {
    c < 0x80 && (c as u8).is_ascii_hexdigit()
}

/// `h(:h){min,max}` over the whole slice (h = 1-4 hex digits); the group count.
fn groups(u: &[u32]) -> Option<usize> {
    let mut n = 0;
    for g in u.split(|&c| c == u32::from(b':')) {
        if !(1..=4).contains(&g.len()) || !g.iter().all(|&c| hex(c)) {
            return None;
        }
        n += 1;
    }
    Some(n)
}

/// `(?:25[0-5]|2[0-4][0-9]|1[0-9]{2}|[1-9]?[0-9])` x4 with dots.
fn ipv4(u: &[u32]) -> bool {
    let parts: Vec<&[u32]> = u.split(|&c| c == u32::from(b'.')).collect();
    parts.len() == 4
        && parts.iter().all(|p| {
            let d: Vec<u8> = p.iter().map(|&c| if (0x30..=0x39).contains(&c) { c as u8 - b'0' } else { 255 }).collect();
            if d.contains(&255) {
                return false;
            }
            match d.len() {
                1 => true,
                2 => d[0] != 0,
                3 => d[0] == 1 || (d[0] == 2 && (d[1] < 5 || (d[1] == 5 && d[2] <= 5))),
                _ => false,
            }
        })
}

/// Hex digits followed by `:` (or by `:` or `]` when `bracket`) in `rest`.
fn hex_colon_count(rest: &[u32], bracket: bool) -> usize {
    rest.windows(2).filter(|w| hex(w[0]) && (w[1] == u32::from(b':') || (bracket && w[1] == u32::from(b']')))).count()
}

fn ipv6_prefix(u: &[u32]) -> bool {
    u.len() >= 5
        && matches!(u[0], 0x49 | 0x69)
        && matches!(u[1], 0x50 | 0x70)
        && matches!(u[2], 0x56 | 0x76)
        && u[3] == u32::from(b'6')
        && u[4] == u32::from(b':')
}

fn find_double_colon(u: &[u32]) -> Option<usize> {
    u.windows(2).position(|w| w[0] == u32::from(b':') && w[1] == u32::from(b':'))
}

/// The bracketed literal; `inner` excludes the brackets, `rest` is the inner
/// text followed by `]` (what the look-aheads see).
fn literal(inner: &[u32]) -> bool {
    let mut rest: Vec<u32> = inner.to_vec();
    rest.push(u32::from(b']'));
    if ipv6_prefix(inner) {
        let a = &inner[5..];
        let ra = &rest[5..];
        // IPv6 full
        if groups(a) == Some(8) {
            return true;
        }
        // IPv6 compressed
        if hex_colon_count(ra, true) < 7 {
            if let Some(k) = find_double_colon(a) {
                let (x, y) = (&a[..k], &a[k + 2..]);
                let ok = |g: &[u32]| g.is_empty() || groups(g).is_some_and(|n| n <= 6);
                if ok(x) && ok(y) {
                    return true;
                }
            }
        }
        // IPv6 with an IPv4 tail
        if let Some(last) = a.iter().rposition(|&c| c == u32::from(b':')) {
            let (head, v4) = (&a[..=last], &a[last + 1..]);
            if ipv4(v4) {
                // full: h(:h){5}:
                if head.len() > 1 && groups(&head[..head.len() - 1]) == Some(6) {
                    return true;
                }
                // compressed: (h(:h){0,3})?::(h(:h){0,3}:)?
                if hex_colon_count(ra, false) < 5 {
                    if let Some(k) = find_double_colon(head) {
                        let (x, y) = (&head[..k], &head[k + 2..]);
                        let xok = x.is_empty() || groups(x).is_some_and(|n| n <= 4);
                        let yok = y.is_empty()
                            || (y.len() > 1
                                && y[y.len() - 1] == u32::from(b':')
                                && groups(&y[..y.len() - 1]).is_some_and(|n| n <= 4));
                        if xok && yok {
                            return true;
                        }
                    }
                }
            }
        }
        return false;
    }
    ipv4(inner)
}

fn domain(m: &Mode, d: &[u32]) -> bool {
    if d.first() == Some(&u32::from(b'[')) {
        return d.len() >= 2 && d[d.len() - 1] == u32::from(b']') && literal(&d[1..d.len() - 1]);
    }
    let labels: Vec<&[u32]> = d.split(|&c| c == u32::from(b'.')).collect();
    if labels.len() < 2 {
        return false;
    }
    let label_ok = |l: &[u32]| -> bool {
        // [a-z0-9]+(?:-+[a-z0-9]+)*, at most 63 characters
        !l.is_empty()
            && l.len() <= 63
            && m.alnum(l[0])
            && m.alnum(l[l.len() - 1])
            && l.iter().all(|&c| m.alnum(c) || c == u32::from(b'-'))
    };
    labels.iter().all(|l| label_ok(l)) && m.alpha(labels[labels.len() - 1][0])
}

/// `filter_var($s, FILTER_VALIDATE_EMAIL, $unicode ? FILTER_FLAG_EMAIL_UNICODE : 0) !== false`.
pub fn validate(s: &str, unicode: bool) -> bool {
    if s.len() > 320 {
        return false;
    }
    let m = Mode { unicode };
    let u: Vec<u32> = if unicode { s.chars().map(|c| c as u32).collect() } else { s.bytes().map(u32::from).collect() };
    if too_long(&u) {
        return false;
    }
    let n = u.len();
    let mut i = 0;
    loop {
        if i < n && u[i] == QUOTE {
            i += 1;
            loop {
                if i >= n {
                    return false;
                }
                let c = u[i];
                if c == QUOTE {
                    i += 1;
                    break;
                }
                if c == BSL {
                    if i + 1 < n && u[i + 1] <= 0x7F {
                        i += 2;
                        continue;
                    }
                    return false;
                }
                if !m.qtext(c) {
                    return false;
                }
                i += 1;
            }
        } else {
            let start = i;
            while i < n && m.atom(u[i]) {
                i += 1;
            }
            if i == start {
                return false;
            }
        }
        if i < n && u[i] == u32::from(b'.') {
            i += 1;
            continue;
        }
        break;
    }
    if i >= n || u[i] != u32::from(b'@') {
        return false;
    }
    domain(&m, &u[i + 1..])
}
