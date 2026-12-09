//! Byte helpers shared by the modules.

/// WSP: SP or HTAB (RFC 5234 B.1), the only whitespace the cookie algorithms trim.
#[inline]
pub(crate) fn is_wsp(b: u8) -> bool {
    b == b' ' || b == b'\t'
}

/// `s` without leading and trailing WSP.
pub(crate) fn trim_wsp(s: &[u8]) -> &[u8] {
    let mut a = 0;
    let mut b = s.len();
    while a < b && is_wsp(s[a]) {
        a += 1;
    }
    while b > a && is_wsp(s[b - 1]) {
        b -= 1;
    }
    &s[a..b]
}

/// The CTLs that make a browser drop a cookie line: %x00-08 / %x0A-1F / %x7F
/// (every CTL except HTAB).
#[inline]
pub(crate) fn is_forbidden_ctl(b: u8) -> bool {
    b <= 0x08 || (0x0A..=0x1F).contains(&b) || b == 0x7F
}

/// Position of the first forbidden CTL.
pub(crate) fn find_forbidden_ctl(s: &[u8]) -> Option<usize> {
    s.iter().position(|&b| is_forbidden_ctl(b))
}

/// `s` starts with `prefix`, ASCII case-insensitively.
pub(crate) fn starts_with_ci(s: &[u8], prefix: &[u8]) -> bool {
    s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix)
}

/// tchar of RFC 9110 §5.6.2.
#[inline]
pub(crate) fn is_tchar(b: u8) -> bool {
    matches!(b,
        b'!' | b'#' | b'$' | b'%' | b'&' | b'\'' | b'*' | b'+' | b'-' | b'.' | b'^' | b'_' | b'`' | b'|' | b'~'
        | b'0'..=b'9' | b'a'..=b'z' | b'A'..=b'Z')
}

/// cookie-octet of §4.1.1: %x21 / %x23-2B / %x2D-3A / %x3C-5B / %x5D-7E.
#[inline]
pub(crate) fn is_cookie_octet(b: u8) -> bool {
    matches!(b, 0x21 | 0x23..=0x2B | 0x2D..=0x3A | 0x3C..=0x5B | 0x5D..=0x7E)
}

/// av-octet of §4.1.1: %x20-3A / %x3C-7E (any CHAR except CTLs or ";").
#[inline]
pub(crate) fn is_av_octet(b: u8) -> bool {
    matches!(b, 0x20..=0x3A | 0x3C..=0x7E)
}
