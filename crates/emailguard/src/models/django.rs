//! Django's `EmailValidator()` (django.core.validators, Django 6.1.4).
//!
//! Python `re` with `IGNORECASE` on a `str` pattern: `[A-Z]` and `[a-z]` also
//! match the four non-ASCII letters that case-fold onto ASCII letters
//! (U+0130 İ, U+0131 ı, U+017F ſ, U+212A Kelvin sign). Lengths are code
//! points.
use crate::ip::{py_ipv4, py_ipv6};
use alloc::vec::Vec;

/// The four characters Python's case-insensitive `[a-z]` adds.
pub(crate) fn py_fold_letter(c: char) -> bool {
    matches!(c, '\u{130}' | '\u{131}' | '\u{17f}' | '\u{212a}')
}

fn user_atext(c: char) -> bool {
    c.is_ascii_alphanumeric() || "-!#$%&'*+/=?^_`{}|~".contains(c) || py_fold_letter(c)
}

fn q1(c: char) -> bool {
    // [\001-\010\013\014\016-\037!#-\[\]-\177] + case folding
    matches!(c, '\u{1}'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '!' | '#'..='[' | ']'..='\u{7f}')
        || py_fold_letter(c)
}

fn q2(c: char) -> bool {
    // [\001-\011\013\014\016-\177] + case folding
    matches!(c, '\u{1}'..='\u{9}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{7f}') || py_fold_letter(c)
}

fn user_ok(u: &[char]) -> bool {
    // dot-atom alternative
    if !u.is_empty() && u.split(|&c| c == '.').all(|w| !w.is_empty() && w.iter().all(|&c| user_atext(c))) {
        return true;
    }
    // quoted-string alternative
    if u.len() < 2 || u[0] != '"' || u[u.len() - 1] != '"' {
        return false;
    }
    let inner = &u[1..u.len() - 1];
    let mut i = 0;
    while i < inner.len() {
        let c = inner[i];
        if c == '\\' {
            if i + 1 < inner.len() && q2(inner[i + 1]) {
                i += 2;
                continue;
            }
            return false;
        }
        if !q1(c) {
            return false;
        }
        i += 1;
    }
    true
}

fn host_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || ('\u{a1}'..='\u{ffff}').contains(&c)
}

fn domain_ok(d: &[char]) -> bool {
    let labels: Vec<&[char]> = d.split(|&c| c == '.').collect();
    if labels.len() < 2 {
        return false;
    }
    let first = labels[0];
    let first_ok = (1..=63).contains(&first.len())
        && host_char(first[0])
        && host_char(first[first.len() - 1])
        && first.iter().all(|&c| host_char(c) || c == '-');
    if !first_ok {
        return false;
    }
    let middle_ok = labels[1..labels.len() - 1].iter().all(|l| {
        (1..=63).contains(&l.len())
            && l[0] != '-'
            && l[l.len() - 1] != '-'
            && l.iter().all(|&c| host_char(c) || c == '-')
    });
    if !middle_ok {
        return false;
    }
    let tld = labels[labels.len() - 1];
    if tld.is_empty() || tld[0] == '-' || tld[tld.len() - 1] == '-' {
        return false;
    }
    let tld_char = |c: char| c.is_ascii_alphabetic() || ('\u{a1}'..='\u{ffff}').contains(&c) || c == '-';
    let alpha = (2..=63).contains(&tld.len()) && tld.iter().all(|&c| tld_char(c));
    let punycode = tld.len() >= 5
        && tld.len() <= 63
        && matches!(tld[0], 'x' | 'X')
        && matches!(tld[1], 'n' | 'N')
        && tld[2] == '-'
        && tld[3] == '-'
        && tld[4..].iter().all(|&c| c.is_ascii_alphanumeric() || py_fold_letter(c));
    alpha || punycode
}

fn literal_ok(d: &[char]) -> bool {
    // \[([A-F0-9:.]+)\]\Z, then validate_ipv46_address
    if d.len() < 3 || d[0] != '[' || d[d.len() - 1] != ']' {
        return false;
    }
    let inner = &d[1..d.len() - 1];
    if !inner.iter().all(|&c| c.is_ascii_hexdigit() || c == ':' || c == '.') {
        return false;
    }
    let s: alloc::string::String = inner.iter().collect();
    py_ipv4(&s) || (s.len() <= 39 && py_ipv6(&s))
}

/// `EmailValidator()(s)` succeeds.
pub fn is_valid(s: &str) -> bool {
    let c: Vec<char> = s.chars().collect();
    if c.is_empty() || !c.contains(&'@') || c.len() > 320 {
        return false;
    }
    let at = c.iter().rposition(|&x| x == '@').unwrap();
    let (user, domain) = (&c[..at], &c[at + 1..]);
    if !user_ok(user) {
        return false;
    }
    if domain.iter().copied().eq("localhost".chars()) {
        return true;
    }
    domain_ok(domain) || literal_ok(domain)
}
