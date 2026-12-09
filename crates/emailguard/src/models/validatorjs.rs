//! validator.js `isEmail(str)` with its default options (validator 13.15.35).
//!
//! JavaScript strings are UTF-16: lengths and the regular expressions (none
//! has the `u` flag) work on code units, so a character outside the BMP is two
//! surrogate units. `isByteLength` counts UTF-8 bytes (`encodeURI`).
use alloc::vec::Vec;

/// JavaScript `\s` (WhiteSpace and LineTerminator).
pub(crate) fn js_space(u: u16) -> bool {
    matches!(
        u,
        0x09..=0x0D | 0x20 | 0xA0 | 0x1680 | 0x2000..=0x200A | 0x2028 | 0x2029 | 0x202F | 0x205F | 0x3000 | 0xFEFF
    )
}

/// `¡-퟿豈-﷏ﷰ-￯` (shared by several classes).
fn utf8_range(u: u16, low: u16) -> bool {
    (low..=0xD7FF).contains(&u) || (0xF900..=0xFDCF).contains(&u) || (0xFDF0..=0xFFEF).contains(&u)
}

fn user_part_unit(u: u16) -> bool {
    // [a-z\d!#\$%&'\*\+\-\/=\?\^_`{\|}~¡-퟿豈-﷏ﷰ-￯] with /i
    if u < 0x80 {
        let c = u as u8;
        return c.is_ascii_alphanumeric() || b"!#$%&'*+-/=?^_`{|}~".contains(&c);
    }
    utf8_range(u, 0xA1)
}

fn quoted_plain_unit(u: u16) -> bool {
    // [\s\x01-\x08\x0b\x0c\x0e-\x1f\x7f\x21\x23-\x5b\x5d-\x7e -퟿豈-﷏ﷰ-￯]
    if u < 0x80 {
        return u != 0 && u != 0x22 && u != 0x5C;
    }
    js_space(u) || utf8_range(u, 0xA0)
}

fn quoted_escaped_unit(u: u16) -> bool {
    // [\x01-\x09\x0b\x0c\x0d-\x7f -퟿豈-﷏ﷰ-￯]
    if u < 0x80 {
        return u != 0 && u != 0x0A;
    }
    utf8_range(u, 0xA0)
}

fn quoted_user(s: &[u16]) -> bool {
    let mut i = 0;
    while i < s.len() {
        if s[i] == u16::from(b'\\') {
            if i + 1 < s.len() && quoted_escaped_unit(s[i + 1]) {
                i += 2;
                continue;
            }
            return false;
        }
        if !quoted_plain_unit(s[i]) {
            return false;
        }
        i += 1;
    }
    true
}

fn utf8_len(s: &[u16]) -> usize {
    // the strings come from valid UTF-8, so surrogates are always paired
    let mut n = 0;
    let mut i = 0;
    while i < s.len() {
        let u = s[i];
        n += if u < 0x80 {
            1
        } else if u < 0x800 {
            2
        } else if (0xD800..0xDC00).contains(&u) {
            i += 1;
            4
        } else {
            3
        };
        i += 1;
    }
    n
}

fn split(s: &[u16], sep: u8) -> Vec<&[u16]> {
    s.split(|&u| u == u16::from(sep)).collect()
}

fn is_fqdn(s: &[u16]) -> bool {
    let parts = split(s, b'.');
    if parts.len() < 2 {
        return false;
    }
    let tld = parts[parts.len() - 1];
    let tld_ok = |t: &[u16]| -> bool {
        // ^([a-z¡-¨ª-퟿豈-﷏ﷰ-￯]{2,}|xn[a-z0-9-]{2,})$ with /i
        let alpha =
            |u: u16| (u < 0x80 && (u as u8).is_ascii_alphabetic()) || (0xA1..=0xA8).contains(&u) || utf8_range(u, 0xAA);
        if t.len() >= 2 && t.iter().all(|&u| alpha(u)) {
            return true;
        }
        t.len() >= 4
            && (t[0] == u16::from(b'x') || t[0] == u16::from(b'X'))
            && (t[1] == u16::from(b'n') || t[1] == u16::from(b'N'))
            && t[2..].iter().all(|&u| u < 0x80 && ((u as u8).is_ascii_alphanumeric() || u == u16::from(b'-')))
    };
    if !tld_ok(tld) || tld.iter().any(|&u| js_space(u)) {
        return false;
    }
    if !tld.is_empty() && tld.iter().all(|&u| u < 0x80 && (u as u8).is_ascii_digit()) {
        return false;
    }
    parts.iter().all(|part| {
        if part.len() > 63 {
            return false;
        }
        if part.is_empty()
            || !part.iter().all(|&u| {
                (u < 0x80 && ((u as u8).is_ascii_alphanumeric() || u == u16::from(b'_') || u == u16::from(b'-')))
                    || u >= 0xA1
            })
        {
            return false;
        }
        if part.iter().any(|&u| (0xFF01..=0xFF5E).contains(&u)) {
            return false;
        }
        if part[0] == u16::from(b'-') || part[part.len() - 1] == u16::from(b'-') {
            return false;
        }
        !part.contains(&u16::from(b'_'))
    })
}

/// `isEmail(s)` with default options.
pub fn is_email(s: &str) -> bool {
    let u: Vec<u16> = s.encode_utf16().collect();
    if u.len() > 254 {
        return false;
    }
    let at = u16::from(b'@');
    let (user, domain): (&[u16], &[u16]) = match u.iter().rposition(|&x| x == at) {
        Some(i) => (&u[..i], &u[i + 1..]),
        None => (&[], &u[..]),
    };
    if utf8_len(user) > 64 || utf8_len(domain) > 254 {
        return false;
    }
    if !is_fqdn(domain) {
        return false;
    }
    let q = u16::from(b'"');
    if user.first() == Some(&q) && user.last() == Some(&q) {
        let inner = if user.len() >= 2 { &user[1..user.len() - 1] } else { &[][..] };
        return quoted_user(inner);
    }
    split(user, b'.').iter().all(|p| !p.is_empty() && p.iter().all(|&x| user_part_unit(x)))
}
