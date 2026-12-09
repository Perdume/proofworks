//! IP address syntax as the modeled libraries check it inside domain literals.
//!
//! Every function takes the text between the brackets.

/// Go `netip.ParseAddr` without a zone, which is what `net.ParseIP` accepts
/// (Go 1.24).
pub fn go_parse_ip(s: &str) -> bool {
    let b = s.as_bytes();
    for &c in b {
        match c {
            b'.' => return go_ipv4_fields(b).is_some(),
            b':' => return go_ipv6(b),
            b'%' => return false,
            _ => {}
        }
    }
    false
}

fn go_ipv4_fields(s: &[u8]) -> Option<[u8; 4]> {
    let mut fields = [0u8; 4];
    let (mut val, mut pos, mut dig_len) = (0u32, 0usize, 0usize);
    for (i, &c) in s.iter().enumerate() {
        if c.is_ascii_digit() {
            if dig_len == 1 && val == 0 {
                return None;
            }
            val = val * 10 + u32::from(c - b'0');
            dig_len += 1;
            if val > 255 {
                return None;
            }
        } else if c == b'.' {
            if i == 0 || i == s.len() - 1 || s[i - 1] == b'.' {
                return None;
            }
            if pos == 3 {
                return None;
            }
            fields[pos] = val as u8;
            pos += 1;
            val = 0;
            dig_len = 0;
        } else {
            return None;
        }
    }
    if pos < 3 {
        return None;
    }
    fields[3] = val as u8;
    Some(fields)
}

fn go_ipv6(input: &[u8]) -> bool {
    // A zone makes net.ParseIP fail (and an empty one fails netip too).
    if input.contains(&b'%') {
        return false;
    }
    let mut s = input;
    let mut ellipsis: isize = -1;
    if s.len() >= 2 && s[0] == b':' && s[1] == b':' {
        ellipsis = 0;
        s = &s[2..];
        if s.is_empty() {
            return true;
        }
    }
    let mut i = 0usize;
    while i < 16 {
        let mut off = 0;
        let mut acc: u32 = 0;
        while off < s.len() {
            let c = s[off];
            let d = match c {
                b'0'..=b'9' => c - b'0',
                b'a'..=b'f' => c - b'a' + 10,
                b'A'..=b'F' => c - b'A' + 10,
                _ => break,
            };
            acc = (acc << 4) + u32::from(d);
            if off > 3 {
                return false;
            }
            if acc > 0xFFFF {
                return false;
            }
            off += 1;
        }
        if off == 0 {
            return false;
        }
        if off < s.len() && s[off] == b'.' {
            if ellipsis < 0 && i != 12 {
                return false;
            }
            if i + 4 > 16 {
                return false;
            }
            if go_ipv4_fields(s).is_none() {
                return false;
            }
            s = &[];
            i += 4;
            break;
        }
        i += 2;
        s = &s[off..];
        if s.is_empty() {
            break;
        }
        if s[0] != b':' || s.len() == 1 {
            return false;
        }
        s = &s[1..];
        if s[0] == b':' {
            if ellipsis >= 0 {
                return false;
            }
            ellipsis = i as isize;
            s = &s[1..];
            if s.is_empty() {
                break;
            }
        }
    }
    if !s.is_empty() {
        return false;
    }
    if i < 16 {
        if ellipsis < 0 {
            return false;
        }
    } else if ellipsis >= 0 {
        return false;
    }
    true
}

/// Python `ipaddress.IPv4Address(s)` (CPython 3.13).
pub fn py_ipv4(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    let octets: alloc::vec::Vec<&str> = s.split('.').collect();
    octets.len() == 4 && octets.iter().all(|o| py_octet(o))
}

fn py_octet(o: &str) -> bool {
    // isascii() and isdigit(): ASCII digits only
    if o.is_empty() || !o.bytes().all(|b| b.is_ascii_digit()) || o.len() > 3 {
        return false;
    }
    if o != "0" && o.starts_with('0') {
        return false;
    }
    o.parse::<u32>().is_ok_and(|v| v <= 255)
}

/// Python `ipaddress.IPv6Address(s)` (CPython 3.13), including a scope id.
pub fn py_ipv6(s: &str) -> bool {
    let addr = match s.split_once('%') {
        None => s,
        Some((a, scope)) => {
            if scope.is_empty() || scope.contains('%') {
                return false;
            }
            a
        }
    };
    py_ipv6_int(addr)
}

fn py_ipv6_int(ip: &str) -> bool {
    if ip.is_empty() {
        return false;
    }
    if ip.chars().count() > 45 {
        return false;
    }
    const HEXTETS: usize = 8;
    let max_parts = HEXTETS + 1;
    // split(':', maxsplit=9)
    let mut parts: alloc::vec::Vec<alloc::string::String> = alloc::vec::Vec::new();
    let mut rest = ip;
    while parts.len() < max_parts {
        match rest.find(':') {
            Some(i) => {
                parts.push(rest[..i].into());
                rest = &rest[i + 1..];
            }
            None => break,
        }
    }
    parts.push(rest.into());
    if parts.len() < 3 {
        return false;
    }
    if parts.last().unwrap().contains('.') {
        let v4 = parts.pop().unwrap();
        if !py_ipv4(&v4) {
            return false;
        }
        // two hextets of the IPv4 value; only their validity matters here
        parts.push("0".into());
        parts.push("0".into());
    }
    if parts.len() > max_parts {
        return false;
    }
    let mut skip: Option<usize> = None;
    for (i, p) in parts.iter().enumerate().take(parts.len() - 1).skip(1) {
        if p.is_empty() {
            if skip.is_some() {
                return false;
            }
            skip = Some(i);
        }
    }
    let (hi, lo) = if let Some(k) = skip {
        let mut hi = k;
        let mut lo = parts.len() - k - 1;
        if parts[0].is_empty() {
            hi -= 1;
            if hi != 0 {
                return false;
            }
        }
        if parts.last().unwrap().is_empty() {
            lo -= 1;
            if lo != 0 {
                return false;
            }
        }
        if (HEXTETS as isize - (hi + lo) as isize) < 1 {
            return false;
        }
        (hi, lo)
    } else {
        if parts.len() != HEXTETS || parts[0].is_empty() || parts.last().unwrap().is_empty() {
            return false;
        }
        (parts.len(), 0)
    };
    let hextet = |h: &str| !h.is_empty() && h.chars().all(|c| c.is_ascii_hexdigit()) && h.len() <= 4;
    parts[..hi].iter().all(|h| hextet(h)) && parts[parts.len() - lo..].iter().all(|h| hextet(h))
}

/// RFC 5321 §4.1.3 `IPv4-address-literal`: `Snum 3("." Snum)`, each Snum 1-3
/// digits with a value of at most 255 (leading zeros are allowed).
pub fn rfc5321_ipv4(s: &str) -> bool {
    let parts: alloc::vec::Vec<&str> = s.split('.').collect();
    parts.len() == 4
        && parts.iter().all(|p| {
            (1..=3).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()) && p.parse::<u32>().unwrap() <= 255
        })
}

/// RFC 5321 §4.1.3 `IPv6-addr` (the text after `IPv6:`).
pub fn rfc5321_ipv6(s: &str) -> bool {
    fn hexes(s: &str) -> Option<usize> {
        // `IPv6-hex *(":" IPv6-hex)` or empty; returns the group count
        if s.is_empty() {
            return Some(0);
        }
        let mut n = 0;
        for g in s.split(':') {
            if !(1..=4).contains(&g.len()) || !g.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            n += 1;
        }
        Some(n)
    }
    // IPv6v4 forms end in an IPv4 literal after the last colon
    let (head, v4) = match s.rfind(':') {
        Some(i) if s[i + 1..].contains('.') => (&s[..=i], Some(&s[i + 1..])),
        _ => (s, None),
    };
    if let Some(v4) = v4 {
        if !rfc5321_ipv4(v4) {
            return false;
        }
        // head ends with ':'
        if let Some(k) = head.find("::") {
            // IPv6v4-comp: [hex *3(":" hex)] "::" [hex *3(":" hex) ":"] v4
            let (a, b) = (&head[..k], &head[k + 2..]);
            let b = if b.is_empty() {
                Some(0)
            } else if let Some(b) = b.strip_suffix(':') {
                if b.is_empty() { None } else { hexes(b) }
            } else {
                None
            };
            match (hexes(a), b) {
                (Some(x), Some(y)) => x <= 4 && y <= 4 && x + y <= 4 && !a.ends_with(':'),
                _ => false,
            }
        } else {
            // IPv6v4-full: hex 5(":" hex) ":" v4
            head.strip_suffix(':').and_then(hexes) == Some(6)
        }
    } else if let Some(k) = s.find("::") {
        // IPv6-comp: [hex *5(":" hex)] "::" [hex *5(":" hex)]
        let (a, b) = (&s[..k], &s[k + 2..]);
        match (hexes(a), hexes(b)) {
            (Some(x), Some(y)) => x <= 6 && y <= 6 && x + y <= 6,
            _ => false,
        }
    } else {
        hexes(s) == Some(8)
    }
}
