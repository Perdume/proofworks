//! Python `email-validator` 2.4.0: `validate_email(s, check_deliverability=False)`
//! with its defaults (no quoted local parts, no domain literals, no display
//! names, globally deliverable domains), returning `.normalized`.
//!
//! Scope: inputs that are all ASCII and have no `xn--` anywhere. Outside it the
//! library runs Unicode NFC normalization, UTS #46 mapping and IDNA 2008 through
//! the `idna` package, which this crate does not reproduce, so the model answers
//! [`crate::models::Reading::Unmodeled`] there.

/// RFC 2142 names the library lower-cases.
const CASE_INSENSITIVE_MAILBOX_NAMES: &[&str] = &[
    "info",
    "marketing",
    "sales",
    "support",
    "abuse",
    "noc",
    "security",
    "postmaster",
    "hostmaster",
    "usenet",
    "news",
    "webmaster",
    "www",
    "uucp",
    "ftp",
];

const SPECIAL_USE_DOMAIN_NAMES: &[&str] = &["arpa", "invalid", "local", "localhost", "onion", "test"];

/// Whether the model covers `s`.
pub fn in_scope(s: &str) -> bool {
    s.is_ascii() && !s.to_ascii_lowercase().contains("xn--")
}

fn atext(c: u8) -> bool {
    c.is_ascii_alphanumeric() || b"_!#$%&'*+-/=?^`{|}~".contains(&c)
}

fn dot_atom_text(s: &[u8]) -> bool {
    !s.is_empty() && s.split(|&c| c == b'.').all(|w| !w.is_empty() && w.iter().all(|&c| atext(c)))
}

/// `validate_email(s, check_deliverability=False).normalized` for an in-scope `s`.
pub fn validate(s: &str) -> Option<alloc::string::String> {
    debug_assert!(in_scope(s));
    let b = s.as_bytes();
    // split_string_at_unquoted_special(email, ("@", "<"))
    let mut inside_quote = false;
    let mut escaped = false;
    let mut split = None;
    for (i, &c) in b.iter().enumerate() {
        if inside_quote {
            if c == b'\\' && !escaped {
                escaped = true;
            } else if c == b'"' && !escaped {
                inside_quote = false;
                escaped = false;
            } else {
                escaped = false;
            }
        } else if c == b'"' {
            inside_quote = true;
        } else if c == b'@' || c == b'<' {
            split = Some(i);
            break;
        }
    }
    let at = split?;
    if b[at] == b'<' {
        // a display name: never allowed with the defaults
        return None;
    }
    let local = &b[..at];
    let domain = &b[at + 1..];
    // unquote_quoted_string(local): a quoted local part is never allowed
    if local.first() == Some(&b'"') {
        return None;
    }
    if !dot_atom_text(local) {
        return None;
    }
    let mut local_out = alloc::string::String::from(core::str::from_utf8(local).ok()?);
    if CASE_INSENSITIVE_MAILBOX_NAMES.contains(&local_out.to_ascii_lowercase().as_str()) {
        local_out = local_out.to_ascii_lowercase();
    }
    // domain
    if domain.is_empty() || domain.len() > 253 {
        return None;
    }
    if domain.first() == Some(&b'[') && domain.last() == Some(&b']') {
        return None;
    }
    if !domain.iter().all(|&c| c.is_ascii_alphanumeric() || c == b'-' || c == b'.') {
        return None;
    }
    let d = alloc::string::String::from(core::str::from_utf8(domain).ok()?).to_ascii_lowercase();
    if d.ends_with('.') || d.starts_with('.') || d.contains("..") {
        return None;
    }
    if d.ends_with('-') || d.starts_with('-') || d.contains(".-") || d.contains("-.") {
        return None;
    }
    for label in d.split('.') {
        let l = label.as_bytes();
        if l.len() >= 4 && &l[2..4] == b"--" && !l[..2].eq_ignore_ascii_case(b"xn") {
            return None;
        }
        if l.len() > 63 {
            return None;
        }
    }
    if !d.contains('.') || !d.as_bytes().last().is_some_and(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    for sp in SPECIAL_USE_DOMAIN_NAMES {
        if d == *sp || (d.len() > sp.len() && d.ends_with(sp) && d.as_bytes()[d.len() - sp.len() - 1] == b'.') {
            return None;
        }
    }
    // validate_email_length: original, normalized and ASCII forms, in UTF-8 bytes
    let normalized = alloc::format!("{local_out}@{d}");
    if local.len() + 1 + domain.len() > 254 || normalized.len() > 254 {
        return None;
    }
    Some(normalized)
}
