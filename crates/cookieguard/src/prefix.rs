//! Cookie name prefixes: `__Secure-` and `__Host-` (RFC 6265bis §4.1.3, §5.4,
//! §5.7 steps 20 to 22).
//!
//! Browsers match the prefixes case-insensitively, so `__HOST-sid` gets the same
//! guarantees as `__Host-sid`. A server that wants to rely on a prefix must
//! still compare names exactly: `__Host-sid` and `__host-sid` are two different
//! cookies, and only the one the server set is the one it should read.

use crate::set_cookie::SetCookie;

/// A cookie name prefix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prefix {
    /// `__Secure-`: the cookie was set with Secure from a secure origin.
    Secure,
    /// `__Host-`: Secure, from a secure origin, host-only, `Path=/`.
    Host,
}

impl Prefix {
    /// The prefix as RFC 6265bis spells it.
    pub fn as_str(self) -> &'static str {
        match self {
            Prefix::Secure => "__Secure-",
            Prefix::Host => "__Host-",
        }
    }

    /// The prefix a browser sees in `name` (case-insensitive, §5.4).
    pub fn of_ci(name: &[u8]) -> Option<Prefix> {
        if crate::text::starts_with_ci(name, b"__Secure-") {
            Some(Prefix::Secure)
        } else if crate::text::starts_with_ci(name, b"__Host-") {
            Some(Prefix::Host)
        } else {
            None
        }
    }

    /// The prefix spelled exactly as RFC 6265bis spells it (§4.1.3, what
    /// servers should send and compare).
    pub fn of_exact(name: &[u8]) -> Option<Prefix> {
        if name.starts_with(b"__Secure-") {
            Some(Prefix::Secure)
        } else if name.starts_with(b"__Host-") {
            Some(Prefix::Host)
        } else {
            None
        }
    }
}

/// A `Set-Cookie` that a conforming browser rejects because of its prefix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Violation {
    /// `__Secure-` (any case) without the Secure attribute.
    SecureWithoutSecure,
    /// `__Host-` (any case) without the Secure attribute.
    HostWithoutSecure,
    /// `__Host-` (any case) with a Domain attribute (one that is non-empty after
    /// dropping a leading dot, so that the cookie would not be host-only).
    HostWithDomain,
    /// `__Host-` (any case) without a Path attribute that resolves to `/`.
    HostPathNotRoot,
    /// A nameless cookie whose value starts with `__Secure-` or `__Host-` (any
    /// case): it would be sent as `__Host-...` and look like a prefixed cookie.
    NamelessImpersonation,
}

impl Violation {
    /// One-line explanation.
    pub fn reason(&self) -> &'static str {
        match self {
            Violation::SecureWithoutSecure => "__Secure- cookies need the Secure attribute",
            Violation::HostWithoutSecure => "__Host- cookies need the Secure attribute",
            Violation::HostWithDomain => "__Host- cookies must not have a Domain attribute",
            Violation::HostPathNotRoot => "__Host- cookies need Path=/",
            Violation::NamelessImpersonation => "a nameless cookie whose value starts with a prefix is always rejected",
        }
    }
}

/// The prefix rules of §5.7 steps 20 to 22 that do not depend on the request,
/// applied to a parsed `Set-Cookie`, with the path a `Path` attribute resolves
/// to when it is not absolute (`default_path`; pass `b"/"` when unknown).
///
/// The request-dependent parts (a secure origin, the Domain matching the host)
/// are in [`crate::jar`]. A `Set-Cookie` with no violation here can still be
/// rejected for those.
pub fn check(c: &SetCookie<'_>, default_path: &[u8]) -> alloc::vec::Vec<Violation> {
    let mut v = alloc::vec::Vec::new();
    match Prefix::of_ci(c.name) {
        Some(Prefix::Secure) if !c.secure() => v.push(Violation::SecureWithoutSecure),
        Some(Prefix::Host) => {
            if !c.secure() {
                v.push(Violation::HostWithoutSecure);
            }
            if c.domain().is_some_and(|d| !d.is_empty()) {
                v.push(Violation::HostWithDomain);
            }
            let path_ok = match c.path() {
                Some(Some(p)) => p == b"/",
                Some(None) => default_path == b"/",
                None => false,
            };
            if !path_ok {
                v.push(Violation::HostPathNotRoot);
            }
        }
        _ => {}
    }
    if c.name.is_empty() && Prefix::of_ci(c.value).is_some() {
        v.push(Violation::NamelessImpersonation);
    }
    v
}
