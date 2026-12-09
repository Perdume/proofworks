//! The base64 decoders behind `!!binary`, each with its own way of reading
//! padding and stray characters (`QQ==QQ==` is `A` to Ruby and Node and
//! `A\x04\x10` to CPython 3.13).

use alloc::vec::Vec;

fn sextet(c: u8, url: bool) -> Option<u8> {
    match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        b'-' if url => Some(62),
        b'_' if url => Some(63),
        _ => None,
    }
}

/// Packs sextets four at a time; a trailing group of two or three gives
/// one or two bytes, a single trailing sextet nothing.
fn pack(vals: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for chunk in vals.chunks(4) {
        let mut acc: u32 = 0;
        for (i, v) in chunk.iter().enumerate() {
            acc |= (*v as u32) << (18 - 6 * i);
        }
        for i in 0..chunk.len() * 6 / 8 {
            out.push((acc >> (16 - 8 * i)) as u8);
        }
    }
    out
}

/// CPython 3.13 `binascii.a2b_base64` (not strict), as `base64.decodebytes`
/// calls it: characters outside the alphabet are skipped, `=` never stops
/// the decoding, and the input is refused when it ends inside a group
/// that the `=` after its last data character do not complete.
pub(super) fn cpython(s: &[u8]) -> Option<Vec<u8>> {
    let mut vals = Vec::new();
    let mut pads = 0;
    for &c in s {
        if c == b'=' {
            if vals.len() % 4 >= 2 {
                pads += 1;
            }
            continue;
        }
        if let Some(v) = sextet(c, false) {
            vals.push(v);
            pads = 0;
        }
    }
    match vals.len() % 4 {
        0 => {}
        1 => return None,
        q => {
            if q + pads < 4 {
                return None;
            }
        }
    }
    Some(pack(&vals))
}

/// Ruby `unpack('m')`: stray characters are skipped, and a `=` in the third
/// or fourth place of a group ends the decoding.
pub(super) fn ruby(s: &[u8]) -> Vec<u8> {
    let n = s.len();
    let mut i = 0;
    let mut vals = Vec::new();
    'outer: loop {
        let start = vals.len();
        for place in 0..4 {
            while i < n && sextet(s[i], false).is_none() {
                if place >= 2 && s[i] == b'=' {
                    break;
                }
                i += 1;
            }
            if i >= n || s[i] == b'=' {
                if place < 2 {
                    vals.truncate(start);
                }
                break 'outer;
            }
            vals.push(sextet(s[i], false).unwrap_or(0));
            i += 1;
        }
    }
    pack(&vals)
}

/// Node's `Buffer.from(s, 'base64')`: the URL-safe alphabet is accepted
/// too, stray characters are skipped, and the first `=` ends the decoding.
pub(super) fn node(s: &[u8]) -> Vec<u8> {
    let mut vals = Vec::new();
    for &c in s {
        if c == b'=' {
            break;
        }
        if let Some(v) = sextet(c, true) {
            vals.push(v);
        }
    }
    pack(&vals)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(b: &[u8]) -> alloc::string::String {
        super::super::hex(b)
    }

    #[test]
    fn cpython_313() {
        // Each pair checked with Python 3.13.18 base64.decodebytes.
        for (s, want) in [
            ("QQ==QQ==", Some("410410")),
            ("Q=Q==", Some("41")),
            ("QQ==Q", None),
            ("QQQ=Q===", Some("410410")),
            ("QQ=", None),
            ("QQQ=a", Some("41041a")),
            ("Q===", None),
            ("QQ==QQQ=", None),
            ("QQ=Q=", Some("4104")),
            ("QQ = =", Some("41")),
            ("QQ=QQQQ=", None),
            ("QQQ=QQQQ=", Some("4104104104")),
        ] {
            assert_eq!(cpython(s.as_bytes()).map(|b| hex(&b)), want.map(alloc::string::String::from), "{s}");
        }
    }

    #[test]
    fn ruby_m() {
        // Each pair checked with Ruby 3.3.6 unpack1("m").
        for (s, want) in [
            ("QQ==QQ==", "41"),
            ("Q=Q==", "41"),
            ("=QQ", "41"),
            ("Q===", ""),
            ("Q=QQ", "4104"),
            ("QQQ=Q===", "4104"),
            ("QQQQQ=Q", "41041041"),
            ("QQ-_", "41"),
            ("QQ!QQ", "410410"),
        ] {
            assert_eq!(hex(&ruby(s.as_bytes())), want, "{s}");
        }
    }

    #[test]
    fn node_buffer() {
        // Each pair checked with Node 22 Buffer.from(s, 'base64').
        for (s, want) in
            [("QQ==QQ==", "41"), ("Q=Q==", ""), ("QQQ=Q===", "4104"), ("QQQQQ", "410410"), ("QQQQQQ", "41041041"), ("QQ-_", "410fbf"), ("QQ!QQ", "410410")]
        {
            assert_eq!(hex(&node(s.as_bytes())), want, "{s}");
        }
    }
}
