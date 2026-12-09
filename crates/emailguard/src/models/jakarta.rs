//! Jakarta Mail `new InternetAddress(s)` (jakarta.mail-api 2.1.5, the parser
//! Angus Mail and every Jakarta EE server use), and the common idiom of calling
//! `validate()` on the result. A port of `InternetAddress.parse` with
//! `strict = true` and of `checkAddress`, on UTF-16 code units as in Java.
//! Domain characters are checked with the JDK's `Character.isLetterOrDigit`
//! (table recorded from OpenJDK 21).
use crate::tables::{JAVA_LETTER_OR_DIGIT, contains};
use alloc::vec::Vec;

type R<T> = Result<T, ()>;

const fn u(c: u8) -> u16 {
    c as u16
}

/// Java `String.trim()`: strip code units <= U+0020 at both ends.
fn trim(s: &[u16]) -> &[u16] {
    let mut a = 0;
    let mut b = s.len();
    while a < b && s[a] <= 0x20 {
        a += 1;
    }
    while b > a && s[b - 1] <= 0x20 {
        b -= 1;
    }
    &s[a..b]
}

fn index_of_any(s: &[u16], any: &[u8], start: usize) -> Option<usize> {
    (start..s.len()).find(|&i| s[i] < 0x80 && any.contains(&(s[i] as u8)))
}

/// `InternetAddress.parse(s, true, parseHdr)` (strict, so every syntax error
/// throws); the addresses it returns.
fn parse(s: &[u16]) -> R<Vec<Vec<u16>>> {
    let length = s.len();
    let (mut start, mut end): (isize, isize) = (-1, -1);
    let mut in_group = false;
    let mut route_addr = false;
    let mut v: Vec<Vec<u16>> = Vec::new();
    let mut index: usize = 0;
    while index < length {
        let c = s[index];
        match c {
            0x28 /* ( */ => {
                if start >= 0 && end == -1 {
                    end = index as isize;
                }
                let mut nesting = 1;
                index += 1;
                while index < length && nesting > 0 {
                    match s[index] {
                        0x5C => index += 1,
                        0x28 => nesting += 1,
                        0x29 => nesting -= 1,
                        _ => {}
                    }
                    index += 1;
                }
                if nesting > 0 {
                    return Err(());
                }
                index -= 1;
            }
            0x29 /* ) */ => return Err(()),
            0x3C /* < */ => {
                if route_addr {
                    return Err(());
                }
                let rindex = index;
                let mut inquote = false;
                index += 1;
                while index < length {
                    match s[index] {
                        0x5C => index += 1,
                        0x22 => inquote = !inquote,
                        0x3E if !inquote => break,
                        _ => {}
                    }
                    index += 1;
                }
                if inquote || index >= length {
                    return Err(());
                }
                if !in_group {
                    start = rindex as isize + 1;
                }
                route_addr = true;
                end = index as isize;
            }
            0x3E /* > */ => return Err(()),
            0x22 /* " */ => {
                if start == -1 {
                    start = index as isize;
                }
                index += 1;
                while index < length {
                    match s[index] {
                        0x5C => index += 1,
                        0x22 => break,
                        _ => {}
                    }
                    index += 1;
                }
                if index >= length {
                    return Err(());
                }
            }
            0x5B /* [ */ => {
                if start == -1 {
                    start = index as isize;
                }
                index += 1;
                while index < length {
                    match s[index] {
                        0x5C => index += 1,
                        0x5D => break,
                        _ => {}
                    }
                    index += 1;
                }
                if index >= length {
                    return Err(());
                }
            }
            0x3B /* ; */ => {
                if start == -1 {
                    route_addr = false;
                    end = -1;
                } else if in_group {
                    in_group = false;
                    v.push(trim(&s[start as usize..=index]).to_vec());
                    route_addr = false;
                    start = -1;
                    end = -1;
                } else {
                    return Err(());
                }
            }
            0x2C /* , */ => {
                if start == -1 {
                    route_addr = false;
                    end = -1;
                } else if in_group {
                    route_addr = false;
                } else {
                    if end == -1 {
                        end = index as isize;
                    }
                    let addr = trim(&s[start as usize..end as usize]).to_vec();
                    check_address(&addr, route_addr, false)?;
                    v.push(addr);
                    route_addr = false;
                    start = -1;
                    end = -1;
                }
            }
            0x3A /* : */ => {
                if in_group {
                    return Err(());
                }
                if start == -1 {
                    start = index as isize;
                }
                in_group = true;
            }
            0x20 | 0x09 | 0x0D | 0x0A => {}
            _ => {
                if start == -1 {
                    start = index as isize;
                }
            }
        }
        index += 1;
    }
    if start >= 0 {
        if end == -1 {
            end = length as isize;
        }
        let addr = trim(&s[start as usize..end as usize]).to_vec();
        check_address(&addr, route_addr, false)?;
        v.push(addr);
    }
    Ok(v)
}

fn special_no_dot(c: u16) -> bool {
    c < 0x80 && b"()<>,;:\\\"[]@".contains(&(c as u8))
}

/// `InternetAddress.checkAddress(addr, routeAddr, validate)`.
fn check_address(addr: &[u16], route_addr: bool, validate: bool) -> R<()> {
    let len = addr.len();
    if len == 0 {
        return Err(());
    }
    let mut start = 0usize;
    if route_addr && addr[0] == u(b'@') {
        let mut st = 0usize;
        while let Some(i) = index_of_any(addr, b",:", st) {
            if addr[st] != u(b'@') {
                return Err(());
            }
            if addr[i] == u(b':') {
                st = i + 1;
                break;
            }
            st = i + 1;
        }
        start = st;
    }
    let mut c: u16 = 0xFFFF;
    let mut lastc: u16;
    let mut inquote = false;
    let mut i = start;
    while i < len {
        lastc = c;
        c = addr[i];
        if c == u(b'\\') || lastc == u(b'\\') {
            i += 1;
            continue;
        }
        if c == u(b'"') {
            if inquote {
                if validate && i + 1 < len && addr[i + 1] != u(b'@') {
                    return Err(());
                }
                inquote = false;
            } else {
                if validate && i != 0 {
                    return Err(());
                }
                inquote = true;
            }
            i += 1;
            continue;
        } else if c == u(b'\r') {
            if i + 1 < len && addr[i + 1] != u(b'\n') {
                return Err(());
            }
        } else if c == u(b'\n') && i + 1 < len && addr[i + 1] != u(b' ') && addr[i + 1] != u(b'\t') {
            return Err(());
        }
        if inquote {
            i += 1;
            continue;
        }
        if c == u(b'.') {
            if i == start {
                return Err(());
            }
            if lastc == u(b'.') {
                return Err(());
            }
        }
        if c == u(b'@') {
            if i == 0 {
                return Err(());
            }
            if lastc == u(b'.') {
                return Err(());
            }
            break;
        }
        if c <= 0x20 || c == 0x7F {
            return Err(());
        }
        if special_no_dot(c) {
            return Err(());
        }
        i += 1;
    }
    if inquote {
        return Err(());
    }
    if c != u(b'@') {
        return if validate { Err(()) } else { Ok(()) };
    }
    let start = i + 1;
    if start >= len {
        return Err(());
    }
    if addr[start] == u(b'.') {
        return Err(());
    }
    let mut inliteral = false;
    let mut lastc: u16 = 0;
    for (k, &c) in addr.iter().enumerate().skip(start) {
        if c == u(b'[') {
            if k != start {
                return Err(());
            }
            inliteral = true;
        } else if c == u(b']') {
            if k != len - 1 {
                return Err(());
            }
            inliteral = false;
        } else if c <= 0x20 || c == 0x7F {
            return Err(());
        } else if !inliteral {
            if !(contains(JAVA_LETTER_OR_DIGIT, u32::from(c)) || c == u(b'-') || c == u(b'.')) {
                return Err(());
            }
            if c == u(b'.') && lastc == u(b'.') {
                return Err(());
            }
        }
        lastc = c;
    }
    if lastc == u(b'.') {
        return Err(());
    }
    Ok(())
}

/// `MimeUtility.unfold(s)` (mail.mime.foldtext defaults to true).
fn unfold(mut s: Vec<u16>) -> Vec<u16> {
    let mut sb: Option<Vec<u16>> = None;
    while let Some(mut i) = index_of_any(&s, b"\r\n", 0) {
        let start = i;
        let slen = s.len();
        i += 1;
        if i < slen && s[i - 1] == u(b'\r') && s[i] == u(b'\n') {
            i += 1;
        }
        let b = sb.get_or_insert_with(Vec::new);
        if start > 0 && s[start - 1] == u(b'\\') {
            b.extend_from_slice(&s[..start - 1]);
            b.extend_from_slice(&s[start..i]);
        } else if i >= slen || s[i] == u(b' ') || s[i] == u(b'\t') {
            b.extend_from_slice(&s[..start]);
        } else {
            b.extend_from_slice(&s[..i]);
        }
        s = s[i..].to_vec();
    }
    match sb {
        Some(mut b) => {
            b.extend_from_slice(&s);
            b
        }
        None => s,
    }
}

fn construct(s: &str) -> R<Vec<u16>> {
    let units: Vec<u16> = s.encode_utf16().collect();
    let a = parse(&units)?;
    if a.len() != 1 {
        return Err(());
    }
    Ok(a.into_iter().next().unwrap())
}

/// `new InternetAddress(s).getAddress()`.
pub fn internet_address(s: &str) -> Option<alloc::string::String> {
    construct(s).ok().map(|a| alloc::string::String::from_utf16_lossy(&a))
}

/// `new InternetAddress(s)` followed by `validate()`.
pub fn internet_address_validated(s: &str) -> Option<alloc::string::String> {
    let a = construct(s).ok()?;
    let is_group = a.last() == Some(&u(b';')) && a.iter().position(|&c| c == u(b':')).is_some_and(|i| i > 0);
    if is_group {
        let ix = a.iter().position(|&c| c == u(b':')).unwrap();
        let list = a[ix + 1..a.len() - 1].to_vec();
        parse(&unfold(list)).ok()?;
    } else {
        check_address(&a, true, true).ok()?;
    }
    Some(alloc::string::String::from_utf16_lossy(&a))
}
